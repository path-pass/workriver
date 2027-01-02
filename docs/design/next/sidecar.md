# next: N2 in detail — the sidecar, its protocol, the Codex adapter

The main document is [README.md](README.md). This file makes fixed what
[runtime.md](runtime.md) leaves to N2 as direction or as "N2 sets it". It changes no
decision of the user and nothing of the N1 side of the seam: the `Runtime` trait and the
notice table of runtime.md section 12 stand as they are, and what this file adds to them is
additive (a field, a notice kind, a method) and is listed in section 12 here. The
processes are those of [services.md](services.md): a sidecar's machine service starts it,
holds its connection and reads its file; the data service keeps every record and runs
every rule. Where this file and services.md differ, services.md holds.

**What is sent to an agent is [delivery.md](delivery.md).** This file has the sidecar's
side of it: the frames (3.3, 3.4), the entries of its file (4.1, 4.2) and what it does
with them (4.4, 4.5).

**Status.** FIXED for N2's build, once reviewed. Where it and a *direction* section of
runtime.md (1, 2, 3, 5, 6, 7, 8) differ, this file holds, and section 13 lists each
difference. Marks: **[one-way]** a door (section 11 collects them); **[two-way]** a name or
a constant; **OPEN n** a choice the user sees, not decided here. None is left in 14.4;
14.1.3 has those of N2.4: OPEN 14 to 19 (four settled by the user: 14 by decision 163, 17 by 162, 18 by 164, 19 by 161, which he lifted again with the decision of 2026-12-06 on answers ([README.md](README.md) section 3.4, the first row of that day's table); 15 and 16 fell away with what the use cases showed) and **four asked by the revision made after the measuring, 21, 22, 23 and 25** (21 and 25 since settled by the user; 20 and 24 were withdrawn with the decision of 2026-12-06 on answers: workriver does not verify what the harness did with an answer). The others are the user's decisions 87 to 100
and are written where they belong.

**Time** (the user's decision 87; the question was «一定要按时间来定吗？»). **Events first: wait
for an event wherever one can come, and keep a deadline only where none ever can.** There
are two deadlines: one launch deadline, which covers the launch up to the harness being
up, and a short forced end at a close. A message that is begun has none.
By the user's decision 100 one more stands on one offer, where no event can come either:
a `denied` card nobody answers is settled as declined after 1 minute (5.5).
Section 14.5 lists every time in this file against that rule; the other values there are
the first version's, not questions for the user.

"Measured" means the Codex app-server probe and the evidence check that followed it
(codex 0.172.0, macOS arm64; a real subscription for two turns, a scripted Responses
stream for the rest) unless N0 (the Claude probe) is named. "Measured in N2.0" is the
spike that followed (the same version and system; a scripted provider, and one live turn
on the subscription). N2.0 read which processes there are and signalled none: a real close
is not verified by it. Two probes followed it on the same version and system, with a
scripted provider and no subscription turn: "the retry probe" (one retry after a denial by
Codex's automatic review; 5.5) and "the exit probe" (what a normal exit of the app-server
leaves; 6.1). "The probe ahead of N3" is the one probe of Claude after N0: the direct
`claude` CLI 2.1.336 on macOS, **with an API key and no subscription login**; its report
is `spikes/n3-ahead/REPORT.md` on the branch `spike/n3-ahead` (never merged). Section 10.1
holds what it measured and what it did not.

**"The use cases", and a name like M13 or Q3**, are the cases of
`crates/workriver-sidecar/tests/codex_real.rs`, run against the real codex-cli
**0.174.0** on macOS arm64 with a scripted Responses stream (14.1.3: what a case is, its
four verdicts, and the table of what each found). Sections 4 to 6 were revised once
from them. Where a sentence says "measured" with no case named it is the older
evidence above, of 0.172.0, of which no frame was kept; where the two differ, the use
case holds and the sentence says so.

## 1. The shape, in one page

```mermaid
flowchart LR
  subgraph data[Data service]
    rows[(rows: deliveries, claim)] --> dispatch[dispatch: give]
    q[one queue] --> consumer[one consumer] --> rows
    pos[(applied position per agent)] --- consumer
  end
  subgraph ms[Machine service]
    conns[the sidecars' connections]
    rt[runtime: spawn, observe, kill, sweep]
  end
  subgraph sc[Sidecar, one per start]
    entries[(output.sqlite: entry, event)] --- core[core: entries, turns, state]
    core --> adapter[adapter: Codex]
  end
  dispatch -- "give, events {after}" --> conns --> entries
  core -- "hello, entry, notices in seq order" --> conns -- "one WebSocket" --> q
  adapter -- "stdin / stdout" --> harness[codex app-server]
  harness --> tools[tool shells, MCP servers]
  rt -. "reads output.sqlite read-only" .-> file
```

1. **One sidecar process per start of an agent, and never a second.** The harness is on
   the sidecar's pipes and dies with it (measured: gone within 50 ms of the sidecar's
   SIGKILL), so there is nothing for a restarted sidecar to come back to. A new start
   replaces a dead sidecar and tries to resume the session unless it is fresh (5.1).
   An old sidecar that appears is refused ([services.md](services.md) section 2). **[one-way]**
2. The sidecar connects to its machine's service and keeps reconnecting for as long
   as it lives; its notices go up that service's one WebSocket to the data service, and
   what it is given comes down the same one ([services.md](services.md) 5). What it reports is first a row of its own file and then a notice, sent in
   the file's order; the data service tells it where to go on from, so nothing is lost
   and nothing applied twice.
3. The entries and the output are one SQLite file per agent, written by the sidecar
   and read by its machine service directly, read-only. The protocol has no read
   messages. The file is the agent's: every start of it opens the same one, goes on with its entries and goes on writing it ([delivery.md](delivery.md) R7); the events of an earlier start are not sent again (3.5). Which processes a dead start left is not judged from it: `harness.json` and `launch.json` are records of processes and are read as before.
4. **The sidecar keeps what its agent was given, and decides.** Every delivery of its
   agent that is not ended is given to it (`give`) and is an entry of its file: to do,
   begun, or ended with its result. The sidecar alone decides when each is carried out and
   which first, and states each entry as it changes (`entry`); the data service records
   what is stated ([delivery.md](delivery.md); sections 4.2, 4.4).
5. `dead` is one local observation: the instance lock is free and the recorded harness
   process is gone. A connection that is lost, late or silent never gives it.

## 2. The process

### 2.1 The machine service's own start

- The data directory is the owner's alone. Both product services need its settings
  ([services.md](services.md) 10). If the directory is missing, both refuse before
  making or locking anything. The development build still makes it with mode 700
  (the manager, 2026-12-15). One that is there is used only when it is a directory (not a link),
  owned by the machine service's effective user, with no group or other permission bit; anything else is refused
  before its lock or its store is opened, and the refusal says how to fix it (`chmod 700`).
  Both services use one function at startup to resolve the parent and check the
  directory under its last name, then use that path for every open except the
  socket, which keeps its configured spelling (the manager, 2026-12-23).
  **That is all that is checked**: what is in the directory (the store's files among it) is
  not refused for its own mode, since the directory keeps every other account out of it;
  and the machine service sets no file mode creation mask of its own, which the sidecar and the
  harness would inherit and apply to the files the harness makes in the user's project.
  **An access control list is not read**: one the user put on their own tree is the user's
  configuration, and what this promises is about the directory's owner and mode.
- The machine service takes `<data>/lock` (an exclusive, non-blocking file lock,
  `File::try_lock` of the standard library) before it opens its own record, and holds it
  while it runs. A second machine service on that directory says so and exits.
  `<data>/lock` is the machine service's alone: the data service's "only one" is a lock
  of its own in the place where the database is ([services.md](services.md) 10), so both
  run on one data directory. **It is
  opened by one function**, the machine service's and that of whatever takes the directory before it starts (the development
  build's `claim`): never through a link, never with a wait (a FIFO there is refused, not
  waited on), only a regular file; so a lock path that is anything else is refused before
  anything of the directory is written.
- In L1 it opens its record before touching previous sidecars. If that fails they
  stay alive. It ends them before binding its local listener, then opens the link
  on the socket file. This replaces the single process order in 14.1.1.
- **It ends the previous sidecars** before it opens its WebSocket to the data service.
  It lists the processes and the instance directories under `agents/` before any send.
  Failure to list either stops the start. A free instance lock proves that no sidecar
  can still act for that agent (6.0, B1). Its process may still be exiting.
  For a held lock whose file does not yet identify a live sidecar of the recorded
  start, it looks again every `look_first` (250 ms), for at most `look_most`
  (5 s) across all such locks. The process named by the file must have a descriptor
  of that file open. This does not prove which process holds the lock. The send checks
  the exact marker in the process's own environment (6.2). It sends only KILL, once.
  After the sends it allows 3 s in all for the locks to come free (6.4).
  The lock's file, `harness.json` and `launch.json` are read without waiting or following
  a link, only as regular files of at most 4 KiB, 64 KiB and 1 MiB respectively.
  At either bound, or when a check or send fails, the opening names the agent and
  its start number if known ([services.md](services.md) 5.3). One unreadable instance
  does not stop the machine. The changed machine start tells the data service of the
  other sidecars' deaths. An ordinary look at an agent the data service has not
  shown closed handles a harness left behind (6.5).
- It reads the user's login shell's PATH once: it runs the login shell (`$SHELL -l -c`)
  with a command that prints the PATH between two marker lines, and takes what is between
  them only when both markers came, within 64 KiB, and the shell exited with success, all
  within 5 s for the whole read (a process the shell left behind that holds the output open
  is not waited for). On any failure it keeps its own PATH and logs it.
- **The machine service is a named identity, and hands no one's marker on** (6.0, rule A item 2).
  Once it holds `<data>/lock` it writes its pid, start time and boot into that file
  (truncated and written whole; the lock's holder is its only writer), before its
  listener is bound and before anything of it can act. Whatever builds a set of
  processes to end reads it there and drops that process and what stands under it: a
  machine service that an agent was asked to start from its shell is under that agent's harness,
  in its session perhaps, and no tie may take it.
  **A stated limit**: between its start and that write, a few file operations, it is not
  yet named. Its entry removes every `WORKRIVER_*` from its own environment before it
  starts a thread or a process, so what it starts inherits none.
  That does not change what the system shows of the machine service's own environment,
  and no environment is evidence against a process (6.0, A2): it is left out by its name
  alone.
- Its queue sends observations and child exits over the WebSocket. Launch, end
  and sweep results go by HTTP to the data service's consumer queue (M8,
  [services.md](services.md) 4.1 and 6.2).

### 2.2 Starting a sidecar (`Runtime::spawn`)

In this order, without waiting for the child, **and with the agent's lock held from step
2 on** (6.0, rule B):

1. Make `<data>/agents/` and `<data>/agents/<agent id>/` (mode 700) if they are not there.
   Each is opened without following a link and used only if it is a directory of this
   account; its mode is set to 700 through that handle. Anything else is `Failed`, and
   nothing is changed or written where it points. Every file below is opened in that
   directory, never through a link and never with a wait: only a regular file is used, and
   anything else under its name fails the spawn.
2. **Hold the lock**, `<that directory>/lock`: the runtime has it already, kept since the
   sweep before this spawn (section 9; 6.0, B3). A spawn the runtime holds no lock for
   is refused (`Failed`), and so is one whose launch is past its deadline (2.7). Then
   write `launch.json` there, with no secret in it. Remove any old temporary name and
   create the temporary file exclusively. Write it in full, sync the file, rename it
   to `launch.json`, then sync the instance directory and finally `agents/` through
   their open handles. The last sync keeps the name of a new instance directory. A failure
   at any step is `Failed`, with no mark and no child, even if the rename succeeded.
   **This write is the count of the agent's starts** (6.0, B5). **Then**, before the
   sidecar is made, the launch's record in `machine.sqlite` is marked `may_have_run`;
   no child is made unless both writes succeeded. So a mark always has a `launch.json`
   beside it, and the mark says "a sidecar of this start may have run", never that
   one did: only its absence proves that none ran:

   | Field | |
   |---|---|
   | `protocol` | The protocol version this machine service speaks (section 3.2) |
   | `agent`, `generation`, `role`, `name` | From the row |
   | `harness`, `harness_path` | The harness and the executable of `machine_harness.path` |
   | `model?`, `dir`, `resume?` | What it is started with; `resume` is `agent.session` |
   | `daemon` | The machine service's address, `ws://127.0.0.1:<port>/api/sidecar` |
   | `home`, `port` | The machine's data directory and the same loopback port as `daemon` in both builds. **The port is fixed while an agent runs.** A machine service that starts again, on any port, ends every sidecar of before (2.1), and the agents started again are given its port |
   | `path` | The login shell's PATH of 2.1 |
   | `marker` | `<agent id>/<generation>/<tag>` (section 6.2) |
3. Start `workriver host --lock-fd N <that directory>`: the machine service's own executable, in a session
   of its own (`setsid`), standard input from `/dev/null`, output and errors appended to
   `sidecar.log` there (moved to `sidecar.log.1` first when over 10 MiB; a link under that
   name is removed and the log made new). **It inherits its standard streams and the
   locked descriptor** (named to it by `--lock-fd`). The descriptor is marked to close at an exec
   from the moment it is opened, and that mark is cleared in this one child only, after
   its fork and after the marking of every other descriptor below; so any other process
   the machine service starts holds a copy only from its fork to its exec. The machine
   service closes its own copy once the child is made, **without unlocking** (an unlock
   through any copy would free the lock for all): from the fork on the child holds the
   lock, whatever becomes of the machine service. Between its fork and its exec the child
   holds a copy of every descriptor the machine service had, its own `<data>/lock` (2.1)
   among them, so a machine service started on that directory in that interval is refused until the exec: 2.1's rule doing
   its work, not a defect; the interval is the fork-to-exec of this spawn, and nothing is
   claimed or replaced in it (N1). Every
   other descriptor of the machine service, found by listing what it holds open (not by its
   descriptor limit, which may have been lowered below one it holds), is marked to close
   at its exec; a list that cannot be read whole, or a descriptor that cannot be marked,
   fails the spawn (and the sidecar does the same for the harness, 2.4). Its environment is the machine service's, plus:

   | Variable | |
   |---|---|
   | `WORKRIVER_SIDECAR_TOKEN` | The sidecar's token (runtime.md 4.1) |
   | `WORKRIVER_AGENT_TOKEN` | The agent's token, for the sidecar to hand on |
   | `WORKRIVER_AGENT` | The marker. The sidecar carries it too, so the process list finds it |

   The names of the first two are **[two-way]**: the machine service and the sidecar are
   one binary at a spawn.
4. Keep the child's handle. Its exit is an event. The thread that sees the exit is started
   before the child, and no child is started if it cannot be; a machine service whose process lets
   the system reap its children (SIGCHLD ignored, or `SA_NOCLDWAIT`) starts none (`Failed`),
   since a pid it holds could then be another process's. The handle goes once the exit is
   recorded. `kill` signals only that child, while it has not exited, after checking just
   before that it is still this process's child, and says what it did: no such child held
   (nothing to do), signalled, or **not now** (it holds the child but cannot show that it is
   still its own, or the signal failed: nothing is sent, it is logged, and the kill stays
   owed, 2.7).

**The runtime keeps no memory of a spawn for `observe` to answer from**: the lock is held
from before `launch.json` is written until the sidecar's death, so a look finds it held
(2.6). What it keeps is that a launch was asked of it: from the moment the sweep before
a spawn is asked until that spawn or until the launch has failed (`kill` says so, and
lets go the lock if the runtime has it by then) it answers `NotStarted` for that
start: while the sweep is put aside for the lock, across a `Swept` sent and not yet
handled, a `Swept` that failed (its record not written included), and a consumer that
started again. **That launch state is one value per start and only moves forward**:
nothing, pending (asked), then spawned (the spawn made or failed) or off (`kill`), never
back. The three calls that are its transitions set it, and nothing else does: the ask of
the sweep before the spawn, for the start its id names, before its record is
touched, and before anything of the ask can return (an ask of an id already running
included); `spawn`; `kill`. A call that finds a later value changes nothing, so their order
does not matter: an ask after a `kill` or a spawn is answered and starts nothing. No record
sets it, and no read: after a restart the runtime keeps none, and the look reads the lock.

`spawn` fails with `HarnessMissing` when `harness_path` is not an executable file, and with
`Failed` when the directory, the file or the process cannot be made.

### 2.3 What the sidecar does first

0. **Keeps its children waitable before it starts anything**, as the machine service checks for
   itself (2.2, step 4): a SIGCHLD it was started with ignored is set back to its default,
   `SA_NOCLDWAIT` is cleared, and the action is read again. One that cannot be read, set,
   or does not hold after: it logs and exits with 78 before it takes anything, since a
   harness the system reaped by itself could have its number taken before a signal
   (6.0, A3).
1. **Locks the descriptor it was given** (`--lock-fd`), exclusive and without a wait,
   **before anything else**: the same open file the machine service locked, so the call succeeds
   and shows that it holds the lock. It uses that descriptor only if it is `<dir>/lock`
   (the same device and file as that name) and never opens the name in its place; it
   marks it to close at an exec again, before it starts anything. Only the machine
   service starts the product's hidden `host`. Its directory is positional. Without
   `--lock-fd` the command reports the missing argument and exits with 2. Only the
   library and development entry allow a start by hand without a descriptor, opening
   the file themselves. A descriptor other than the lock or a lock it cannot take
   is reported and ends the start with 75. It tries once.
2. Reads `launch.json`, then **writes who it is into the lock's file**: its pid, start
   time, boot and start number (truncated and written whole; the lock's holder is its
   only writer), as the machine service does with its own lock (2.1), and **into exactly one
   file**: the descriptor it locked is a regular file with one name (one link), that name
   is `<dir>/lock` itself and no link, before the write and after it. Otherwise nothing is
   cut or written; a name replaced while it was written is an error, never a write.
   **Assumed, and stated**: a live lock's name is never replaced (a data directory is
   restored only with its machine service and its sidecars stopped). This is the one record by
   which anything else may call a process "the sidecar of this agent" (6.0, rule A item
   1; 6.4). **Whole or not at all**: when it cannot be written (its start or the boot
   cannot be read, or the write fails) the sidecar logs it and exits with 78 before it
   connects or starts anything, since a sidecar that cannot be named could not be
   identified by 6.4 and would hold the lock with no one able to end it as the sidecar;
   its exit frees the lock and the launch fails by the ordinary path. There is no
   "running unnamed" state. Then it opens `output.sqlite` (section 4.1), **settles the
   entries the start before left** (4.2), before it connects, so that what it then says
   is of the file as it is, and removes the two token
   variables from its own environment after reading them.
3. Connects, says `hello` with no state (the harness is not up), and waits for `give`.
   **It starts no harness before it has read its first `give`.** A close of this start in
   it: no harness is started, the close is carried out on nothing (section 6.1) and
   `closed` reported.
4. Otherwise starts the harness (2.4), and on the adapter's "up" reports the first `state`
   with the session and whatever model and version are known (X11 completes the launch on it).
   No message is begun before the data service says that it recorded this (`recorded`, 3.4).

The sidecar finds its machine service by `launch.json`'s `daemon`, at every connection.

### 2.4 The harness process

- Started by the adapter's command line (section 5.1) in `dir`, **as the leader of a new
  session and process group** (`setsid`), with pipes for its input, output and errors and
  no other descriptor of the sidecar's (found and marked as 2.2 does it). Its
  errors go into the output as `notice` events.
- Its environment is the sidecar's own (the machine service's), changed so:

  | | |
  |---|---|
  | `PATH` | The directory of the sidecar's own executable, then `path` of `launch.json`: `workriver` in the agent's shell is the machine service's own version (measured: a tool found our command only when its directory was on the inherited PATH) |
  | `WORKRIVER_TOKEN` | The agent's token |
  | `WORKRIVER_AGENT` | The marker |
  | `WORKRIVER_HOME`, `WORKRIVER_PORT` | From `home` and `port`. The agent client reads only the port and `WORKRIVER_TOKEN`. These names are **[two-way]** as a shell does not outlive its start, and every start ends with its machine service (2.1) |
  | Removed | `WORKRIVER_SIDECAR_TOKEN`, `WORKRIVER_AGENT_TOKEN`, and what the adapter lists as the harness's own per-session variables (a machine service started from inside an agent's shell must not pass that agent's on) |
- For L3 the machine keeps the two tokens with the child in memory. Only
  the agent token gives the agent's name and start for a local command.
  A stopped or closed report on that sidecar's authenticated connection
  ends this right. A failed spawn gives none. A signal that ends the
  child, its exit or a later start ends the right too. The machine checks
  the right and inserts the row under that child's lock. Only a successful
  later start of the same agent can hold the child table while waiting
  for that insert, to revoke the old start before registering the new
  one without letting a deadline kill miss it. Losing a connection
  alone changes neither. Once accepted, a row goes by the identity in
  the row even after this right ends. A new machine process ends old
  sidecars before listening and takes no tokens from files. The machine
  listener takes the sidecar upgrade and the agent requests of
  [permissions.md](permissions.md) section 2. A development harness
  uses the same entry as a product harness. Both get the machine's port.
  After a restart the new token of the same agent can read its earlier
  receipts (R25). M-KSave checks this without sending the command again.
- **Before** it starts the harness the sidecar writes `harness.json` (temporary name,
  renamed) with `generation` (the start number) alone: "a harness of this start is being started". Right
  after the start it writes it again with `generation`, `pid`, `start` (the process's
  start time; left out when it could not be read, never written as 0), `pgid`, `sid`,
  and `boot`: the system's name for this run of the machine (6.0, rule A item 3: Linux
  `/proc/sys/kernel/random/boot_id`, macOS `kern.bootsessionuuid`; a text, compared
  whole), **[one-way]** as the other names are. A boot that cannot be read is left out,
  and such a file is not whole (2.6). The `launch` row has `boot` too,
  for what that start's rows record (4.3). **An identity read from a file is
  compared only under its boot** (6.0, A3). It is what `observe` reads (2.6).
- **The sidecar sets no time limit on the harness's start.** What ends a start that fails
  is an event: the harness's exit, or the adapter's `Failed` (an error reply to the
  handshake or to the thread's start). Then the sidecar ends what is left as a close does
  (6.1), reports `state stopped` with the reason, and exits (2.8). A harness that neither
  comes up nor exits is ended by the one launch deadline, the machine's (2.7).
- **A start whose setting up fails once the harness's process exists** (`harness.json`
  naming it, its input, the threads that read its output and wait for its exit) **is ended
  as every end is**: what its launch ties, taken while the leader is held, gets TERM, then
  KILL 2 s after to what is left, one process a signal, all within the forced end of a
  close (6.1), its clock running from before the snapshot. The leader is reaped only once
  its exit is seen; one that has not exited by the forced end is reported `alive`, nothing
  more is sent to it, and it is waited for by a thread of its own.

### 2.5 When its connection is gone, and when it comes back

- The sidecar goes on: the harness runs, the turn continues, every event is written to the
  file. Its connection is gone when its machine service is, and also while that service
  is cut off from the data service, which closes its sidecars' connections and answers a
  connect with 503 meanwhile ([services.md](services.md) 5.3). From L3 the agent's own commands
  are kept by the machine service while it lives (services.md 7) and fail while it is
  gone; that is the agent's to see.
- It connects again after 250 ms, doubling to 5 s, with jitter, **without limit**: a
  sidecar whose machine service never comes back waits, and its agent with it. The one
  retry rule: at each failure the wait doubles up to its bound, and starts again from the first only if what failed had lived longer than the bound (`workriver-sidecar`'s `backoff`), so one hung up at each `hello` is tried again at most every
  5 s. This
  follows from "a restart of the data service stops no agent" (an upgrade takes as long
  as it takes) and is decided here, not asked. A restart of the machine service is not
  waited out: it ends this sidecar (2.1). Each connection begins with `hello`.
- **The connection is refused for good** (HTTP 401 at the upgrade: the token is ended or
  unknown; or `refused`, 3.2):
  - A sidecar that has started no harness exits at once. It holds nothing.
  - One whose token is ended and whose harness runs is a process of a start the row has
    left (runtime.md 12.4), or of a start its machine service could not end at its start
    (2.1, 2.7: the row stays lost at it). It stays, tries again every 60 s, is in the
    process list under its marker, and is ended by the user's sweep (6.4). No reaction
    signals it.
  - One sent `refused` (3.2) carries out section 6.1 at once and exits.
- **A signal to the sidecar** (TERM, INT, HUP: a sweep, or a hand) is a close by hand: it
  carries out section 6.1 and reports `closed`. With no close arrived S7 records it as
  runtime.md 12.3 says (closed by workriver: there is no close row, and nothing else says
  who closed). This confirms S7's treatment; nothing
  is added to it. A KILL is the sidecar's death (section 2.6); the machine service's KILL
  at its own start (2.1) is the one signal it sends a sidecar unasked. What the user's sweep of an
  agent that does not answer leaves, whichever of the two happens, is 6.4 (the user's
  decision 95).

### 2.6 `dead`, and the way to it when a sidecar hangs with its lock

`Runtime::observe(agent, generation)`, two system calls and one small file, never a wait:

| Sees | Answers |
|---|---|
| The machine accepted the start and has neither spawned nor failed it (2.2). Or, at opening, the look for a row still `starting` shows nothing running and the machine has no record of that order | `NotStarted`. In the first case the machine knows this without looking. The consumer leaves the row as it is, claims nothing over it, and sends the same start order (section 9) |
| The instance lock cannot be taken (it tries; if it got it, it holds it across the look and releases it after). A sidecar holds it, from before its `launch.json` was written (6.0, B1); or an execution of this runtime does, and the look comes again at its end. The look also says whether the lock's file names a live sidecar of the start `launch.json` names, for the page and for 6.4: "held, by nothing identified" is shown as that | `NotKnown` |
| The lock is free, and `harness.json` is absent, names another start, or names a process (`pid`, `start`, under `boot`) that is not running (another boot; no process of this account with that pid and start; or one that has exited and is not reaped) | `Dead` |
| The directory, `harness.json` or the process cannot be read or looked at; the file makes no sense, or is not a regular file of at most 64 KiB (it is opened without a wait and without following a link); or it names a process but not whole: an identity is `pid`, `start`, `pgid`, `sid` and `boot` all there, and the boot of this run could be read to compare, and a `start` of 0 (what an older sidecar wrote when it could not read one) is no start | `NotKnown`, the reason logged; looked at again as a running harness is. **`Dead` only on evidence** |
| The lock is free and `harness.json` names this start alone, as the record made before the harness's start has it (no `pid`, `start`, `pgid` or `sid`: the sidecar died while it started the harness) | `NotKnown` while that file is younger than the forced end of a close (6.1): the harness, if it was started, loses its pipes and goes. **After that, `Dead` only on evidence, as everywhere**: the harness carries this start's marker (2.4), so the look reads the table, and with no process that shows that exact marker it is `Dead`. With one, or with a table that cannot be read, it stays `NotKnown`: the page says "its sidecar died while it started the harness; these processes of it still run", they are in the list (6.3), and the user's force-end is the way out (6.4; the lock is free). **A stated limit, with its bound**: both must hold: the sidecar died between the return of the harness's start and the write of its identity, which is the next statement after that start; and that harness's own environment cannot be read. Then no marker shows it and this answers `Dead` beside a harness that lives. No adapter starts such a program, and each adapter's contract test asserts that its harness's marker is read. Nothing more is built for it in this slice |
| The lock is free and that process still runs | `NotKnown`; observed again |
| The directory is missing | `Dead`: nothing was ever spawned for that agent here (the claim was committed and the machine service stopped before the spawn) |

**When an unbound agent is observed again: on an event, not on a clock.** For as long as
an agent's close is not accounted for and it has no binding:

- A sidecar that is this machine service's child: its exit is the event (2.2).
- A sidecar that is not (one of before its restart that it could not end, 2.1): the
  runtime keeps one thread per such start blocked in a wait for the instance lock. The
  wait returns when the holder is gone; the thread lets the lock go at once (it never
  uses it, never hands it on: 6.0, B6), wakes the executions put aside for it, and the
  machine service looks, as at a child's exit. It is the one waiter of that agent's lock
  in the machine service, started by whatever found the lock held and needs it.
  The thread ends there. So a `lost` agent whose sidecar dies later becomes `stopped` by
  itself, when it dies. A thread that cannot be started leaves no mark that one waits, and
  the repeated look below takes its place.
- The lock is free and the recorded harness process still runs: no event comes from a
  process that is not ours, on every system, without code of each system's own; the
  machine service looks again after 250 ms, doubling to 5 s (**[two-way]**; an exit event of
  the system, `kqueue` or a pid file descriptor, can replace this later). The doubling
  starts again from 250 ms when the start binds, or when a look answers anything but
  "the recorded harness runs". A look that could not read or identify what it looked at
  arranges its own retry, 250 ms doubling to 5 s while such looks follow one another; the
  two pauses do not carry over into each other. A harness lives
  a moment longer than its pipes, so this ends by itself in all but the second case below,
  **and there the machine service ends that one process itself** (the user's decision 88; 6.5):
  each of these observations is where it checks and signals.
- The lock is free and this start's `harness.json` has no process yet: the machine
  service looks again when the file reaches the age of a close's forced end (5 s), and
  then as for a recorded harness that still runs, while the table shows a process of that
  start's marker.

**Whatever answered `NotKnown` owes the next look**, and that is the machine service
([services.md](services.md) 5.2). Only its runtime knows which of the four it saw, so
each time it answers `NotKnown` it has arranged the event that brings the next look (the
child's exit, the lock's thread, a timer of its own), and it sends that look's
observation up by itself. The data service asks for a look only at a connection's
opening and keeps no timer for an agent the machine does not show dead; its own timer is
for a step of its own that did not complete (section 12).

**Two cases where a close cannot be immediate**, and what the user sees in each:

1. **A sidecar that hangs while it holds its lock** gives `NotKnown` for ever: the row is
   `lost` (or `starting`), and a close stays not ended. The page shows on the agent "its sidecar
   does not answer", with its processes (6.3). **The way to `dead`
   is the user's sweep** (6.4) of those processes: the sidecar among them gets TERM, then
   KILL; the kernel frees its lock; the lock's event brings the next observation, `Dead`,
   and the close is carried out by the machine service (runtime.md 12.2: the marker sweep, then
   `closed`). **Nothing in workriver ends such a process by itself, after any time**
   (the user's decision 88, the former OPEN 3): what such a sidecar is doing is not
   known, and ending it is the user's. **One case is decided otherwise by the user: a
   machine service that has restarted ends the sidecars of before itself**, at its
   start, as its own start's work: a sidecar lives and ends with its machine service
   ([services.md](services.md) S2, 5.3). Their agents are started again, and each new
   start says what the one before it left ([delivery.md](delivery.md) R7).
2. **The sidecar is gone (its lock is free) and the harness it recorded does not exit**
   (hung, or stuck in its own exit; measured for Codex: gone within 50 ms; not measured
   for a harness in the middle of a turn). The row is `lost` and `NotKnown` for as long
   as that process lives. Nothing here is unknown: the sidecar is certainly gone, and the
   process is the one our own sidecar recorded (`pid`, `start`). **The machine service
   ends that one process itself, after checking its pid and start time again** (decision 88; 6.5):
   it is what the sidecar would have ended. The next observation answers `Dead` and what
   was owed goes on as in case 1. The page shows "its sidecar is gone; its harness
   process is still running" while observations still find that process. The grace periods
   and the next observation determine how long the line stays visible (6.5). If the signal could
   not be sent or did not end it, the user's force-end is the way out, and here it needs
   no sidecar to act: the lock is free, so the machine service is the hand (6.4). Where the system
   lets nothing be signalled safely, the page names the pid to end by hand, and the next
   look answers `Dead` once it is gone.

The page shows case 1's line when the row has had no binding for 45 s while its lock is
held (the silence bound of 3.1, the one time no event can replace), and case 2's while
the process is observed. In both cases it offers "end its processes" only beside a
close that cannot complete (6.4).

### 2.7 A launch always ends

Before X25 a close prevents the order. After X25 there is one O1 for Before
and spawn. A team stop before the first batch requires X2's close in that batch.
**A close asked while the launch is in progress waits as a
delivery** (the user's decision 86, which replaces decision 80: no refusal, and
the page does not disable Close). Its row is all that says it arrived, from its arrival. When the sidecar
says `hello` the close is in its first `give` and has the smallest number, so it
closes at once: no harness is started if none was, and no prompt is written (2.3). A pause can hold that batch (3.4). If the sidecar never connects, the launch deadline below fails the launch, the
start is known dead, and the data service carries the close out through the machine
service as any close of a dead start (runtime.md 12.2; [delivery.md](delivery.md) R8:
the marker sweep, then `closed`).

| The launch | Ends by |
|---|---|
| `spawn` fails | X11 fails it at once (runtime.md 12.1 item 5) |
| The child exits before "up" | Its exit is kept; the launch fails when `observe` says `Dead` (runtime.md 12.1 item 5) |
| The harness exits, or refuses its handshake or its thread, before "up" | The sidecar reports `state stopped` with the reason (2.4); X11 fails it |
| **The row is still `starting` at the launch deadline** (the sidecar never said `hello`; or it said it and no "up" came: the harness neither came up nor exited; or the sidecar went silent) | **`T_launch` after the launch's ask (the sweep before its spawn first asked: below, and B8), one deadline for the whole launch up to the harness being up** (120 s in the first version; decision 87; it covers the sweep every spawn waits for, section 9): **the consumer has the machine service end the sidecar child it holds for that start** (the order "end a sidecar", [services.md](services.md) 6.2) (`Runtime::kill`, section 12: KILL through the child's handle, so the process is certain; a runtime that holds no such child does nothing). **A kill that cannot be done now** (the runtime holds the child but cannot show that it is still its own, or the signal failed: 2.2) sends nothing, and the deadline stays owed until the row is settled: it comes again after the pause of an unsettled step, and the row's state and start number are read again then. An uncertain signal is never sent. The exit follows the second row. **With no spawn made yet** (the runtime says `NotStarted`: the sweep before it has not reported, is put aside for the lock, or failed and is asked again) the launch fails as a failed `spawn` does, first row: nothing was spawned; the runtime is told (`kill`), lets the lock go if it keeps it, and answers `NotStarted` no longer; that sweep's worker, if it still runs, finds another fence at the next start (6.0, B5), and its `Swept`, if it still comes, starts nothing (section 9). If that sidecar had started a harness, the harness loses its pipes; one that still does not go is ended by the machine service (6.5), and what else outlives it is a leftover (6.3). A start has no event that says "it will never come up", so this deadline stays |
| After a restart of the machine service: `starting`, no child of it, `Dead` | Carry out a close of it that is not ended, by the marker sweep. With none, claim a new start (runtime.md 12.2) |
| After a restart of the data service, or after the consumer started again from a panic: a row found `starting`, `NotKnown` | **The deadline is the recorded one**, not a new one. The machine service still holds the child. Its `hello` binds if it lives, and its "up" completes the launch for as long as the launch has not been failed, before the deadline or after it: the deadline gives the right to end a launch, it ends none by itself. At the deadline, or found past it, the machine service is asked to end the child as above |
| After a restart of the machine service: a sidecar of before that could not be ended (2.1) | It never binds again. The opening leaves the agent `lost` and ends both tokens of that start. A sidecar that has started no harness exits on the refusal (2.5). An ordinary look reports its death when proved. One still running is left to the user's sweep (6.4) |

**The deadline is a time kept with the launch, and the timer only brings the consumer to
it** (6.0, B8). **Its origin is the machine's**: when the sweep before a spawn is first
asked, in the pass that follows the claim's commit, the runtime
writes the deadline into that action's record in `machine.sqlite`: the boot, and
`T_launch` ahead on the boot's own clock, the one that goes on while the machine sleeps
and that no setting of the calendar moves (Linux `CLOCK_BOOTTIME`, macOS
`CLOCK_MONOTONIC`). Asked again, the record keeps the time it has. So it is one time for
every reader: the consumer that started again, the machine service that started again
(under another boot nothing of that launch runs any more, and the look says `Dead`). **It is
read where the effect is made**: `spawn`, holding the lock, refuses a launch that is past
it, read at its last step (after `launch.json` and the launch's mark, just before the
child), so nothing that delays the machine between Before and the spawn, or the spawn
itself, can start a launch late. A launch refused there has its `launch.json` and its mark:
it is one that may have run, and the next start's sweep treats it so (6.0, B5). The machine
answers the start's order with the time left, a duration and never a time
([services.md](services.md) 6.2), and the consumer arms its timer for that; it keeps no
time of its own. **The row's `state_since` is what the page
shows, never this clock**: what passes between the claim's commit and that first ask is
the consumer's own delay and is not counted. **Only the launch's ask makes its record**:
the read of the time only reads, and the consumer reads it after the ask. **A row found
`starting` with no such record** (the file was lost, its sidecar living or not) **keeps no
time and arms no timer**: nothing of workriver acts at that deadline (no child of it is
held: the last row of the table), and no spawn of that start comes without an ask,
which makes a record. The page's "starting: it did not come up" then shows at once for
such a row, not `T_launch` after the restart. The record is not made up either: an
unmarked launch record says the start never ran, so the sweep before the next start
would look for nothing of one that did run. **The
timer is a prompt, not the deadline**: it is armed for what is left by the recorded
clock, and when it fires the time is read again and, if it is not yet due, armed again.
The queue's own clock may stand still while the machine sleeps, so after a sleep the
launch can be failed late, by at most what was left of `T_launch`; nothing is started
late, since `spawn` reads the recorded clock itself.

The launch deadline is one timer per start, kept by the shell around the consumer
(runtime.md 12.1 item 4) and asked for by the consumer **when it first meets the row
`starting` at that start in its life with a time read**: after the launch's ask, at
the claim, or at the consumer's start for a row found `starting`; its time is the recorded
one. A read that fails is made again after the pause; one that finds no time arms nothing,
and the row is met again at its next step. `T_launch` is a constant of the machine service. The sidecar has no deadline of its own for the start (2.4).

### 2.8 When the harness dies and the sidecar lives

1. The sidecar sees the exit while it holds the leader unreaped (`waitid` with `WNOWAIT`),
   ends the members of the harness's group (TERM, then KILL, in the forced end of 6.1),
   **each by a signal of its own and none that rule A's item 2 drops** (6.0),
   so that what is in that group goes with it, then reaps. It runs no marker sweep: no close was
   asked, and what a tool shell detached is a leftover for the user (6.3). Measured in
   N2.0 for Codex: the group holds the harness alone. An stdio MCP server leads a group
   of its own; it loses its pipes with the harness, and one that stays is a leftover,
   listed when the start gave it the marker (6.2).
2. It settles the entries that were tied to that process, in its file first
   ([delivery.md](delivery.md) section 5): a begun message or answer without its evidence
   ends `unknown`; a begun stop ends `effect` (its turn has ended); a close of that start
   ends `effect`; a to-do stop or answer ends `not_done`; **a to-do message stays to do**, for
   the agent's next start. Then the span that was open ends `unknown`. With a close begun
   it reports `closed` instead of step 3.
3. It writes and reports `state stopped` with the reason.
4. **It exits when step 3 is written**, and no later than the forced end of 6.1 after
   step 1. The lock is free when the process is gone. One wait inside that forced end, as built
   in N2.1: a sidecar that is connected and has not yet been sent `events` (3.5) waits
   for it before it exits, so that the `stopped` or `closed` of this moment is sent and
   not only written (a close in the first `give` of 2.3 is the case). Not connected: it
   does not wait.

## 3. The connection

### 3.1 Transport and bounds

`GET /api/sidecar`, upgraded to a WebSocket, on the machine service's local listener,
with `Authorization: Bearer <sidecar token>`. The data service turns the token into
`sidecar(agent, generation)`, the agent and its start number, before the upgrade; an
ended or unknown token, or one that is not a sidecar's, gets 401 and no upgrade. A read
that fails (the store), or a machine service cut off from the data service, is not a
refusal: 503, no upgrade, and the sidecar tries again as after a connection that failed.
The frames are as built; between the machine service and the data service they travel
the one WebSocket in both directions ([services.md](services.md) 4.1). Every frame is one JSON-RPC 2.0 notification in a text frame
(`{"jsonrpc":"2.0","method":…,"params":…}`): **no frame has an id and none is answered.**
What a side does with something it does not know is 3.2.

| Bound | Value **[two-way]** | Its expiry means |
|---|---|---|
| One frame | 64 MiB | The connection is closed. A lost connection |
| The machine service's end of a connection | in order | A refusal or other frame published before a `hang_up` is written, then the close. At the `hang_up` the reader stops at once (nothing of that connection is read, authenticated or queued after it: a frame's authentication, which reads the store, runs apart from the reader, and what it gives after the end is dropped), and the writer is given 2 s **from that moment**, counted by the writer itself whatever the reader is doing, then cut. A connection dropped for a full buffer is cut at once. A reader waiting for room in the queue does not hold its end up. Each connection's end is told once (`Disconnected`), whatever ended it, a panic in its handling among it: a guard made when the connection's line is made takes the line away, cuts the writer and tells the end when it goes |
| The first frame after the upgrade must be `hello` | 10 s | The connection is closed. Nothing was bound, nothing changes |
| Ping, by both sides | Every 15 s | — |
| Nothing received (no frame, no pong) | 45 s | The side closes the connection. For the machine service this is `Disconnected`, sent up as that connection's end ([services.md](services.md) 5.2): it looks, and the answer is `NotKnown` or `Dead` by section 2.6. **Never `dead` from the connection.** A connection that closes is an event and needs no bound: both ends are on one computer, and a process that dies closes its socket. This bound is for the one case that gives no event, a process that hangs with its socket open |
| The machine service's buffer of frames to one sidecar | 256 frames; the first `give` of a binding is always admitted | The connection is dropped (runtime.md 12.1 item 2) |
| A connection's share of the machine service's queue | 64 notices | Its reader waits; the sidecar's sends slow down. Nothing is dropped |
| The sidecar's reconnect | 250 ms doubling to 5 s; back to 250 ms only after a connection that lived longer than 5 s | — |
| The consumer's pause after a panic | 200 ms doubling to 30 s; back to 200 ms only after a panic of a consumer that had lived longer than 30 s | — |

In the terms of liveness's three answers (runtime.md 12.2): `alive` is a binding;
every expiry above ends at most a binding; `dead` comes only from section 2.6.

### 3.2 The protocol's version

`hello.protocol` is an integer, **3** since a start's record is said to its sidecar
(`recorded`, 3.4). 2 had no such frame: a sidecar of 3 under a data service of 2 would wait
for it for ever, and a machine of 2 cannot decode it. 1 was the frames of `take` and `ask`,
before `give` and `entry`. A sidecar is started by its machine service
from that service's own executable and is never served by another start of it (2.1), so
**between a sidecar and its machine service there is nothing between versions**
([services.md](services.md) section 2, U15): the two always speak one version, and a new
field, method, kind of request or value is simply added.

**A frame that travels on to the data service belongs to `/api/v1/`**
([services.md](services.md) section 2, U13). A machine and the data service can be of
different versions, and these frames are what they exchange: a field that is not known is
ignored, and every other difference of builds is a new `hello.protocol`, refused at
`hello`. **`hello`'s method and its `params.protocol` are the same in every protocol**, and
nothing else of it is: the data service reads the number of a connection's first `hello` by
itself, before it decodes the frame as its own build's, and another number is refused
(`refused`, `protocol`, then the close) whatever the rest of that `hello` is; nothing of it
reaches the consumer. **It is read so at both doors**: a sidecar's own connection to its
machine service, and the machine's link, where the machine service at the other end may be of
another build. Over the link the consumer is told the number alone. It refuses that connection
(`refused`, `protocol`, then the close) and no other of the link, and leaves with the agent a
reason which names the side to update: that machine when its number is the smaller, else where
the data service runs. A start still `starting` fails with it. **Who updates does the data
service first, then the machines** ([getting-started.md](../../getting-started.md)): a data
service built before this check takes the `hello` of a newer sidecar and never says `recorded`.
**A frame that does not decode is a program error**, met by the fault path of the
side that reads it: the data service logs one line and closes the connection, nothing of
the frame is applied and nothing after it on that connection is read; the sidecar writes one line on its standard error and
ends the connection as a lost one, which it makes again as after any.

- A field of a delivery that the sidecar does not know is ignored, as any field.
  **A delivery whose `kind` the sidecar does not know** is stated
  ended `not_done`, `cannot_read`, each time it is given, and no entry is made of it: the
  file holds the four kinds the sidecar knows (3.4: the outer part is fixed, so the id can
  always be read).
- **`kind` in `pending_added` is an open set** (`question` and
  `denied` are the first two beyond the approvals, 5.5): a request of a kind the page has
  no card for is opened and shown as any other, and the page draws what it can (the
  summary, the options or the form, the request whole).
- **`refused`** is what an old start that appears is given ([services.md](services.md)
  5.3): its `hello` is refused by the data service, which has recorded that start's
  death; the machine service passes `refused` on, closes, and binds nothing. The sidecar carries out section 6.1 at once and exits. **A refused
  sidecar is given nothing**: it has no binding.

### 3.3 Sidecar → data service

Every notice but `hello`, `entry` and `head` **is an event row of the sidecar's file first**
and carries that row's `seq` (section 3.5). Those three report the state, and **what they
report was made durable first**: in one input every commit comes before them, so a
`hello`'s `head` describes the file after the commit of everything that
input settled (a limit passed while the connection was down, 4.5). The one exception is
`background`, below the table. Fields beyond N1's `Notice` are marked +.

| Method | Params | Notes |
|---|---|---|
| `hello` | `protocol`, `agent`, `generation`, `harness`, `state?` (`idle` / `working` / `blocked`; absent before the harness is up), `turn`, `session?`, `runs_model?`, `runs_version?`, `head` (+: its last `seq`), `file` (+: the file's identity, 3.5), `unusable?` (+: the reason, present while the sidecar's note "the harness cannot be used" stands; **what a `hello` states of it is what holds**: present, the fact is set; absent, it is emptied; section 8.2), `background?` (+: below) | The first frame of every connection. `agent` and `generation` decide nothing: the token does |
| `state` | `seq`, `state`, `turn`, `session?`, `runs_model?`, `runs_version?`, `runs_mode?` | The first after "up" carries the session and any model and version reported (X11). A later one carries `runs_model` when the session first names its model or changes it (5B.1). `runs_mode`: the session mode the harness itself reports, where it reports one (10.2); recorded and shown, never set or checked |
| `stopped` | `seq`, `reason?`, `no_session?` | The harness died or never came up. Only a missing resume target (5B.2) carries `no_session: true`. Absent means false. An older data service ignores the field and records the usual launch failure (3.2) |
| `unusable` (+) | `seq`, `reason`, `text?` | The note is set: a turn failed, or a write was answered, with an error that means the harness cannot be used now. `reason`: `quota`, `sign_in`; the adapter's list (8.2) |
| `usable` (+) | `seq` | The note ended (8.2) |
| `entry` (+) | `id`, `state` (`todo` / `begun` / `ended`), `result` and `reason?` (an ended entry's only), `generation?`, `turn?` | **One entry of the file as it is, after its commit** ([delivery.md](delivery.md) section 6): when it is made, begun, put back to do or ended, and for each delivery of a `give`. An ended entry names its `result`: one that does not is no frame (3.2). `generation` and `turn` as the entry has them (4.1): from begun on. Not an event, no `seq`, never replayed: one that was lost is made again when the next `give` names its delivery |
| `turn_ended` | `seq`, `turn`, `how`, `why?` (+) | It names no delivery and moves none. `how`: `finished` / `interrupted` / `unknown` (4.5), as the harness said it; nothing is concluded from it. `why`: `failed` for a turn that failed, whatever its error (one that means "cannot be used now" is reported by `unusable` before it); absent for a turn that ended normally |
| `pending_added` (+) | `seq`, `request`, `turn`, `kind`, `summary`, `cwd?`, `why?`, `why_kind?`, `source?`, `options` (each `id`, and `label?`) or `form` | X19. The whole request is the event row `request` names (4.3), read from the output at the data service (section 7). **An option of a kind workriver knows carries its `id` alone and the page writes its text** (the i18n dictionaries; the ids are in 5.5). `label` is only for an option the adapter has no id for: the harness's own words, shown as they came |
| `pending_settled` (+) | `seq`, `request`, `how`: `answered` / `withdrawn` / `gone` | X19 |
| `notice` (+) | `seq`, `text`, `level` | S8: N3's classifier refusal; nothing of N2 posts for it |
| `compacted` (+) | `seq` | |
| `head` (+) | `head`, `background?` (+: below) | "The output grew", at most one per 200 ms; also one of its own when `background` changed (below). Never replayed |
| `closed` | `seq`, `outcome` (its three lists, `ended`, `alive`, `unverifiable`, always; `incomplete` when not empty; one that lacks a list does not decode) | S7 |

**An entry's `state`, `result` and `reason` are spelled** **[one-way]**, since they are
kept in the file (4.1), as bare strings: the three states above; `effect`, `not_done`,
`unknown`, `taken_back`; `refused`, `no_output`, `turn_ended`, `request_ended`, `cannot_read`
([delivery.md](delivery.md) section 4). For an answer to a request, which result is
stated when is the answer's table of 5.5; the request's state is the request's own table
there. No other place maps either.

**`background {text, count}`: the commands a harness runs on while its agent is idle**, the
first one's text and the number of all. Absent means none. It is for the agent's line on the
page alone ([page.md](page.md) 5.3). It is a snapshot of now, written in no row and in no
file, so it can be up to 100 ms ahead of the row of the frame it came from, and nothing is
recorded from it.

- **It is said only while the state is `idle`.** In a turn an open command may be the turn's
  own.
- **With the output's `head`**: every change comes with a line of the harness that gives a
  row, so it is said within 300 ms (100 to commit the row, 200 for the `head`). That is the
  sidecar's own interval; the page follows later (page.md 5.3).
- **In a `head` of its own**, when it is another than this connection was last told: just
  before an `idle` row, so that the line changes once, and at `events` (3.5). Such a `head`
  names the last committed `seq`, as any other does. While the window is full it stays owed.
  What is said is what holds when the frame is handed over, so changes in between are merged.
- **`text`** is the first line that is not blank, trimmed, at most 200 characters and then
  "…". Both ends hold it to that, whatever was sent. A count of zero, or no such line, is none.
- **An older side** sends none, or ignores it, and the page shows plain idle. `PROTOCOL` stays.

Turned down: a field of `state` (each change would be a row, kept and copied for the life of
the start, and the text would be in the output a teamlead reads), and a method of its own (an
older side cannot decode one and ends the connection).

### 3.4 Data service → sidecar

**During the pause of [machines.md](machines.md) 7.3** a `hello` with a state
gets an empty first `give` followed by `events`. Without a state the connection
stays at `hello` sent until the pause ends. The data service accepts reports
on it as on any bound connection, though the sidecar sends none before the
first `give`. Even an empty first `give` could
start a harness. At the end of the pause the ordinary first batch below goes to
a sidecar still waiting, with a close first if owed. A sidecar already bound
gets only the deliveries still owed. Its cursor stays where it is.

| Method | Params | Notes |
|---|---|---|
| `give` (+) | `deliveries` | After each `hello`, first, once per binding: every delivery of the agent that is not ended, which may be none. After the commit that wrote or voided a delivery: that one ([delivery.md](delivery.md) R2). The sidecar orders them itself (R4) |
| (all) | — | **A frame is acted on in one place: on a binding only.** A connection goes through the protocol's phases, and admission reads that one value: **connecting**; **`hello` sent**, its own first `give` not read: not bound; **bound**, from the moment its own first `give` is read (that `give` is the data service's word that the connection is a binding); **refused**, from a `refused` on it: it binds nothing more, a `give` on it included, and the sidecar closes (3.2). A connection that is not bound acts on nothing, however it came |
| `events` (+) | `after` | Once per binding, right after its first `give`: "send me what follows this position" (3.5) |
| `recorded` (+) | `seq` | After the commit that applied the first `state` of a start (the one with the session), if the row runs by it: that `state`'s `seq`. None when X11 did not complete the launch (it had failed, or its close is owed). Again at each binding, right after `events` and with its position, if the row runs and no close is owed: the one before may be lost. Said twice, it changes nothing |
| `refused` (+) | `reason` | Then the machine service closes. 3.2 |

**A frame is sent or its connection ends.** Over the machine's link all of its connections, the
orders and the reads share one channel. A frame, a `hang_up` or an order that it does not take
ends the link, and the next opening says everything again; a read or a check of programs that
it does not take fails for the one who asked.

**A start is recorded, then its first message is begun.** The sidecar keeps the `seq` of its
start's first `state`; the start is recorded once a `recorded`, read on a binding, names that
`seq` or a later one, and stays so for that start whatever its connection does. **A position
does not say it**: `events {after}` says what the data service read, and it reads past a first
`state` that completes no launch because a close is owed; during a pause of work the first
`give` cannot bring that close. It is a
part of "free" ([delivery.md](delivery.md) section 5), so it holds for every role and every
kind of start. Before it, an agent could run its first command while the data service still
had its start as `starting`, and a teamlead's was refused (permissions.md T2: the team is not
working). If either side ends between the two, the message is still to do in the file: it is
neither lost nor done twice. **Turned down**: the data service holding messages back (a start
that failed leaves its message to do in the file, and the next start needs no `give` to begin
it; and only the sidecar decides when, R4); recording the start before the harness runs (the
record would be untrue); **taking the commands of a team that is still `starting`** (who calls
is proved, but "up" would have a second writer, without the session X11 records, and every
rule that asks for a working team its exception); sending `events` a second time (it moves the
cursor back).

A delivery is `{id, kind, what, order_no, no, void, begun}`
([delivery.md](delivery.md) section 6) with `what` one of `prompt {text, asked_for?}`,
`stop {generation, turn}`, `answer {generation, request, answer}`, `close {generation}`,
spelled **[one-way]**: `{"prompt":{"text":…}}`,
`{"prompt":{"text":…,"asked_for":2}}`, `{"stop":{"generation":…,"turn":…}}`,
`{"answer":{"generation":…,"request":…,"answer":…}}`, `{"close":{"generation":…}}`. An
answer that names an option is `{"option":"<id>"}`; an answer to a form is the form's own
(5.5). `generation` is the start a stop, an answer or a close names: one of a start that
is over is settled by [delivery.md](delivery.md) section 5 (a stop and an answer
`not_done`, a close `effect`), not dropped. `asked_for` is on the user's message whose
draft is the id of a question's card the recipient wrote ([chat.md](chat.md) section 7), and
absent on every other: the number of the start that asked, from the card's own draft. A
sidecar puts the message into its running turn only when that is its own start; an entry kept
in the file since an earlier start waits for "free" as any message. So does one made without
it, and a sidecar from before it reads the text alone.

**A delivery's id** is the data service's text, and from N2 on it is kept in files
**[one-way]**: `prompt:<thing_id>/<recipient>` (the message's id; the recipient as chat stores it),
`order:<thing_id>` for a stop or an answer, `close:<thing_id>` for a close
([data.md](data.md) `delivery`). The sidecar
compares it whole and reads nothing in it. Two closes of one start are two entries; the
sidecar carries out the first, and both end `effect` with it.

**The rule of reading these frames.** No frame refuses a field it does not know. A
delivery's `kind` is read as text and its `what` as JSON as it came: the sidecar turns them
into what it can do, decoded there once (the entry holds what it asks, typed). A `what`
that does not read as its kind is the delivery's entry ended `not_done`, `cannot_read`; a
`kind` it does not know makes no entry and is stated ended `not_done`, `cannot_read`, each
time it is given (3.2). Either is stated as any entry, never a frame refused. A delivery's outer part (`id`,
`kind`, `order_no`, `no`, `void`, `begun`) is typed in the frame, each field required, and a change of its form is a new protocol,
refused at `hello`: a `give` whose outer part does not parse is a frame that does not decode
(3.2), as any other. An entry's `reason`, and `unusable`'s, is text to the data service.

### 3.5 The event position: nothing lost, nothing twice

- **The sidecar sends in one order, and only rows of its own start.** It has one
  cursor into its file. The file spans the agent's starts and its `seq` runs on
  across them, while a new start's position begins at 0; so on `events {after}` the
  cursor is set to **the greater of `after` and the `seq` just before this start's
  first row** (use the file's current head if this start has no row yet, or 0 if
  the file is empty). From then on it sends, in `seq` order, the notice of every event row
  above the cursor that has one (4.3 says which kinds do), whether the row was written
  before this connection or after. A row of an earlier start is never sent: its
  `stopped` or `closed` carries no start number and would be taken for this one's. Before
  `events` arrives it sends nothing but `hello` and the `entry` statements of its first
  `give`, which are no events. So what a connection carries is always a
  suffix of this start's rows, in order. At `events` a `head` goes first if what runs in the
  background (3.3) is then, the first `give` carried out, another than `hello` said.
- **The data service keeps what it applied, one position per agent**
  ([services.md](services.md) 5.1): `agent_position` (key `agent_id`; `generation`,
  `file`, `seq`; [data.md](data.md) section 6.1). **A position is a position in one file of
  one start**: `file` is the file's identity, 128 random bits made with the file
  (`meta.file`, 4.1), kept by every later open and given in every `hello`. A position that
  names another start or another file is at that one's beginning, 0: so a new start begins
  at 0 whatever the file's `seq` is, and a file that was lost and made again in its place
  (another identity) is read from its beginning. Section 9 records zero explicitly at
  the first accepted `hello` of a restart outside a pause. The start number alone
  distinguishes it from a reconnect, even at zero. No event has been applied at
  zero. A reconnect never resets the position.
- **A notice with a `seq` is applied only if it is above the agent's position**, and that
  position is written **in the same unit**. So a crash, a store fault or a dropped binding
  before the commit leaves the position behind. If the same start binds again,
  it replays the notice. A notice at or below the position is dropped silently.
- **A notice that runtime.md 12.3's conditions refuse moves the position all the same**: it was read
  and decided; only a unit that failed leaves the position behind.
- **A report that cannot be applied is a fault of ours**: the failure is logged and ends
  the binding. The position does not move. Only one line of "needs you" counts
  the failure (runtime.md 12.7).
- **A `hello` whose `file` is not the one a position names** is of a file that replaced
  it: the position is at the new file's beginning, and every row of the start in it is
  applied above 0. What the lost rows said is not known and is not made up. A `hello` of
  the same file with a `head` below the recorded position is refused on that connection
  alone. The reason stays beside the agent until a binding or a proven death (machines.md 7.3).
- **A live frame of a start the row has left ends its binding**, before any other
  exit (a report already applied) and again in every unit that moves a position.
- At a binding the consumer reads the position in this `hello`'s file and publishes
  `give`, then, always, `events {after}` from it.
- **`hello` is a snapshot and replay is history, and they agree by runtime.md 12.3's rows**: the row
  takes `hello`'s state and turn; a replayed `state` of that turn or an earlier one moves
  nothing (S2), and a replayed `turn_ended` raises the turn and nothing else (S6). No
  `ended` is inferred from `hello`.
- **An `entry` is outside the position**: it has no `seq`, is not checked against the
  position and does not move it. It is the entry as it is, and applying it twice changes
  nothing ([delivery.md](delivery.md) R6).
- This position is runtime.md 12.3's "one more thing to match". It replaces no row of that table.

### 3.6 What the entry and the consumer do with a connection

Unchanged from runtime.md 12.1 item 4; N2 adds only: each accepted WebSocket gets its
`Connection` from one counter of the machine service, never reused in its life; the
reader tags every event with it; a notice on a connection that is not the bound one is
dropped and that connection hung up. (This answers the deferred point about a superseded
connection of the same start: the notice is told by its connection, not by its start
number.)

## 4. The sidecar's file, its entries, and what it holds

### 4.1 The file **[one-way]**

`<data>/agents/<agent id>/output.sqlite`: one per agent, across its starts. WAL
journal, `synchronous = FULL`. Written by the sidecar alone; read by anyone through
`workriver-sidecar`'s reader, read-only (section 7). **All SQL of this file is in the
sidecar's package**: it is the one place outside the store package that holds any
([services.md](services.md) U6).

**What "durable" means here, and its limit.** A committed transaction survives the
sidecar being killed, which is what section 4.2 rests on. The user accepted that a
power loss can lose the last committed mark and the next start can then write one
message a second time (decision 123). On macOS `fullfsync` stays off for commits.

The manager chose `checkpoint_fullfsync = ON` on macOS. When both databases are
on the same disk, the data service's full flush at commit also flushes the rows
already written to the sidecar's WAL. A checkpoint flushes the pages it writes
back before SQLite reuses that WAL. Together these keep the rows the data service
has stored in the source file across a power loss. The tail it has yet to store
can still be lost and its row numbers reused. The same-disk guarantee does not
extend to a second machine. Killing a process does not test a power loss.
For the measured cost on one Mac see machines.md 11, item 12. For output
latency the sidecar, in a testing build, marks the return of its successful
commit. The row's `at` was set earlier.

```sql
meta(key TEXT PRIMARY KEY, value TEXT)                     -- format = 4; file = its identity (3.5)
event(seq INTEGER PRIMARY KEY AUTOINCREMENT,
      generation INTEGER NOT NULL, turn INTEGER NOT NULL,
      kind TEXT NOT NULL, at TEXT NOT NULL,
      raw_size INTEGER,              -- the frame's bytes as received, NULL with no frame.
                                     -- Before body and raw, so it is read without them
      body TEXT NOT NULL,            -- JSON
      raw TEXT)                      -- the harness's frame as received: compressed, a BLOB,
                                     -- or as it came, TEXT; or NULL (below)
  index (turn, seq); index (kind, seq)
  index (item, generation, seq) of the `tool` rows -- item: body's `item`, NULL for a body
                                     -- that is not JSON; a file request's change (5.5)
entry(id TEXT PRIMARY KEY,           -- the delivery's id
      kind TEXT NOT NULL,            -- prompt / stop / answer / close
      what TEXT,                     -- JSON: the content as given; NULL once ended
      order_no INTEGER NOT NULL,     -- the two numbers of the order
      no INTEGER NOT NULL,           --   (delivery.md R4)
      void INTEGER NOT NULL,         -- 0 / 1: taken back
      state TEXT NOT NULL,           -- todo / begun / ended
      result TEXT,                   -- effect / not_done / unknown / taken_back
      reason TEXT,                   -- of not_done
      generation INTEGER,            -- a message: the start it was begun in; a stop, an
                                     -- answer, a close: the start its `what` names
      turn INTEGER,                  -- the span of that start (4.5): the one a message's
                                     -- prompt begins, the one a stop or an answer names.
                                     -- Both set when begun, kept at the end whatever the
                                     -- result, emptied when put back to do
      at TEXT NOT NULL)
```

**An entry is the agent's, not one start's** ([delivery.md](delivery.md) R7): its key is
the delivery's id alone, and every start of the agent reads and writes the same rows.

Event rows are appended in generation order. The sidecar reads the last row's sequence
and generation together. If that generation is earlier than this start, there is no
first row of this generation and nothing to replay. This leaves the reads of the
entries and of a resumed session's history unchanged.

**What a row means is part of the format.** Format 3 has no `raw_size`, and its `raw` is
always the frame as it came. Format 4 keeps the frame compressed. **A new file is made in
format 4; one of format 3 is read, and written on, in format 3 to its end**, uncompressed.
No earlier format was released. No writer changes a file's format in place, so a reader that
opened a file reads it in that format to its end. The format is read before anything that
only one of the two has. A file of any other format is not opened for writing (below), and
every reader meets it as unreadable. So a workriver that knows format 3 alone cannot start an
agent whose file is of format 4 ([data.md](data.md) section 5).

**A file is made new only when there is nothing in it**, no table (a start cut short before its
first commit leaves one). A file whose `format` this version does not know, or that has tables
and no `format`, is not opened for writing, and nothing is written to it: the format is read
before anything else is done to the file, the journal mode included. Every reader meets either
as unreadable, and a file with nothing in it as one that is not ready. The sidecar logs the reason and exits with a status of its own
(74, **[two-way]**). **It does not report `stopped`**: that notice is a row of this file
first (3.3), and this is the file it may not write. (The text had both; the check of
slice N2.1 found that they cannot both hold.) The machine service learns of it as of any sidecar
that exits before "up": the child's exit, `observe` (2.6), a failed launch (2.7). The
reason is in `sidecar.log`. No row is ever deleted from the file.

**`event.raw`: what the harness returns is kept whole** (the user's decision 98:
«sqllite不要删字段 返回的全部都保存下来»; and decision 99 for streamed deltas:
«我要的就是完整的输出 结果上是完整的原始帧就可以»). **[one-way]**

- **Every frame the sidecar reads from the harness's output, but a streamed delta, is
  kept, as received, in `raw` of one row**: the line as it came, its bytes as text, not
  parsed and written again, so no field is dropped and none is renamed. `body` stays
  what 4.3 says: the mapped fields are how the core, the data service and the page understand
  an event, and they do not change.
- **A streamed delta keeps its mapped text and no `raw`** (decision 99, the former
  OPEN 12). A delta is a frame that carries one piece of an item's text or output while
  it streams, and gives `delta` rows only. **Only a piece that is kept loses its frame**: a
  delta of a kind the adapter does not know, or with no text or no item to name, is an
  `other` row with its frame, whole. So is one of Codex's that does not name its thread and its
  turn: what its item's name holds within is then not known. An empty name is none. **One kind leaves nothing at all**: Claude's
  `signature_delta`, neither frame nor row: by the vendor's schema the thinking block's own frame
  has the signature (5B.3). What the user wants kept is the complete
  output, and that is the frame of the **completed item**, which is kept whole and holds
  the whole text and output. So a `delta` row's `raw` is always NULL, and **one `delta` row
  holds the pieces of several delta frames**: the core adds a piece's text to the newest row
  not yet committed, `frame` rows passed over, when that is a `delta` of the same item (one
  with a name), `of` and turn, and its body stays below 64 KiB as it is stored, far from the
  4 MiB above which a row is sent up in parts. **An item's name holds within one thread and one
  turn of the harness**: Codex's deltas name both, the adapter gives them with the piece, and the
  core joins only pieces of the same; they are in no row. (Claude's item has its message's id in
  its name, which is enough.) A piece after any other row begins a row of its
  own, so none stands before a row it followed. The row has the `seq` and the time of its
  first piece; a piece that joins takes no `seq`. Both harnesses get it, and an adapter may
  join pieces before that. What is not
  kept: how the text was cut into pieces and when each came within 100 ms (the envelope of a
  delta names the thread, the turn and the item, which the completed frame names too). The
  pieces of an item that never completed (a turn cut by a crash) are in their `delta`
  rows as mapped text, with no frame. **What the use cases showed** (M3, 0.174.0): for an
  agent message, a reasoning summary, a reasoning text and a plan the completed item's
  frame holds its deltas byte for byte. **For a command's output the completed item
  holds the deltas in order and begins with a first chunk that came in no delta**: the
  completed frame is still the whole, and the `delta` rows of a command are less than
  it. So a command's output shown while it streams lacks its beginning until the item
  completes, and that of a command that never completed stays without it: a stated
  limit, not patched here. A file change's output did not stream in any case (not
  triggered); a very long output was not run.
- **One frame, one `raw`.** A frame that gives one row: that row. A frame that gives
  several rows (a turn's end that also changes the state): the first of them, and the
  others have NULL. A frame the adapter makes no event of: a row of kind `frame` (4.3),
  which is there only to hold it. No row's `raw` holds two frames. The rule in one
  place: the line is kept with the first row it gives, unless that row is a `delta`. A
  row no frame gave (`prompt`, `closed`, a `state` the core derived) has NULL.
- **A picture a tool returned is in `raw` alone.** In the `output` of a `tool` row with
  `phase` `completed`, a block of exactly one of these shapes, in the list named, loses `data`
  and gets `bytes` (the length decoded) and `sha256` (of the decoded bytes, in hex) in its
  place:

  | From | The list | The block |
  |---|---|---|
  | Claude | `output` | `{"type": "image", "source": {"type": "base64", "media_type", "data"}}` |
  | Codex, the result of an MCP call of status `completed` | `output.content` | `{"type": "image", "data", "mimeType"}` |

  Only when its type is `image/…`, its `data` is longer than 4 KiB and base64 throughout, and
  **this very row keeps the frame** and fits a page with it (4 MiB, the frame counted as
  received, section 7): the picture can then always be read back. **The row says which blocks
  these are**: `pictures`, a field of the body beside `output`, is the list of their places in
  the list named, from 0, and is there only when one lost its `data`. It counts in the size that
  has to fit. A reader goes by it alone and never by a block's shape: a tool can itself return
  the length and the SHA-256 of a picture it did not give. Of several results in one
  frame the first row alone keeps it, so the others keep their pictures. Everything else stays as
  it came: a request and its options, a tool's `input`, `structuredContent`, `_meta`, an error,
  the result of a call that failed. The adapter says where the blocks are, since it knows the
  shapes; the core, which knows the row that took the frame, takes the bytes out. The harness's
  own frame may hold the picture twice, as Claude's does; compressed (below), both together take
  less room than one as base64.
- **"As received" at the edges.** `raw` holds the line's bytes whether or not they are
  valid UTF-8: SQLite stores the bytes as given, compressed or not, and the reader hands
  them back as bytes (the page shows a byte that is no text as a replacement mark). A line
  longer than the line reader's bound is cut there by the
  reader before the core sees it: `raw` then holds that head and not the line, which is
  the stated limit of "whole". The bound is **[two-way]**: 64 MiB, against a largest frame
  of 35,885 bytes in a full run of the use cases (M11: a reply to
  `experimentalFeature/list`).
- **Compressed when that is smaller** (format 4): a BLOB is one zstd frame of level 3 with
  zstd's own checksum; a TEXT is the bytes as they came, which also a frame is that could
  not be compressed. **What is kept is not trusted**: a size above the line reader's bound,
  a TEXT that is not of `raw_size` bytes, a BLOB that is empty or not below `raw_size`, a
  `raw` without its size or a size without `raw` is an error of that row, told from the two
  lengths before any of `raw` is read. No more than `raw_size` bytes are unpacked; a BLOB that
  gives more or fewer, or has anything behind the end of its one frame, is the same error.
- **Opaque and harness-specific.** The core does not read it: it is handed the line
  together with the facts the adapter made of it, and stores it. Neither service parses
  it, and nothing of workriver's rules depends on it. Whoever reads it reads Codex's (or
  Claude's) own format, of the version in that start's `launch` row.
- **What it does not hold**: what workriver writes *to* the harness (a prompt's text is
  its `prompt` row; an answer is its delivery, in the database); the harness's error
  output, which is not frames and is `notice` rows whole already (2.4).
- It is written in the same transaction as its row (for a `delta`, the batch of 4.3).

**What was kept before decision 98, and what "everything" adds** (Codex):

| The frames | Before | Now |
|---|---|---|
| A server request of the three approval kinds, and a question | Whole, as `native` of the `request` row | The same, and `raw` |
| A frame the adapter has no kind for; a server request it refuses | Whole, as `native` of an `other` row | The same, and `raw` |
| An item started or completed (a message, reasoning, a command, a file change, an MCP or web call) | The mapped fields of `message`, `reasoning`, `tool`. Dropped: every other field of the item (for a command: its actions as Codex parsed them, its duration and times, its source, its process id) | Whole |
| **Streamed deltas** (a message's text, a command's output) | The text added, as a `delta` row. Dropped: the envelope (the thread, the turn and the item it names) | **The same as before: mapped text, no `raw`** (decision 99). The completed item's frame, in the row above, is whole |
| A turn started or completed | A `turn` row's mapped fields | Whole |
| **Notifications the adapter reads and makes no row of**: token usage after each step (only the last of a turn went into its `turn` row), a rate-limit update (it only prompts a read), `serverRequest/resolved` (it gave `settled`), a thread's start, a deprecation notice | Not kept, or one mapped value of them | Whole, as `frame` rows or on the row they give |
| **Replies to our own requests**: to the handshake, to the thread's start or resume, to `turn/start`, to an interrupt, to a rate-limit read, to the retry call of 5.5 | The mapped values (`launch`, a result, the quota) | Whole |

**What it costs.** From the frames the Codex probe kept (a selection of 198, not whole
traces, so these are sizes of a frame and not of a day): a delta about 250 bytes, an
item about 430 to 500, a turn's end about 540, a usage update about 510, a reply about
290. The mapped text of a delta is a few characters. So:

- The file has one frame of some hundred bytes beside each row that is not a `delta`, and a
  `frame` row for each notification that gave none. A completed item repeats the text its
  deltas streamed, as its mapped row already does. A request's frame and an `other` row's are
  in the file twice, as `native` and as `raw`, and left so.
- Compressing a frame, measured on made-up ones with the release build on one Mac, both formats
  in turn: a picture's of 1 MB is kept in 376 kB, a tool's text of 20 kB in 6.4 kB, a stream
  frame of 235 bytes in 170. A commit of the picture took 2.7 ms in place of 6.8 (median), of
  the text 0.22 in place of 0.16, of 1,000 stream frames 6.4 in place of 2.0. The longest of 580
  took 30 ms; in format 3, 31.
- **Deltas add nothing** (decision 99). Had they been kept, they would have been almost
  all of the cost: a delta's frame is about fifty times its text (a message of 2,000
  characters in pieces of about four is some 500 frames, about 125 KiB for 2 KiB of
  text). An estimate, since the size of a piece was not measured; it no longer decides
  anything.

**What the pictures, the joined pieces, the two kinds of 4.3 and the compression save.** The
sizes were counted after 35 hours of one installation: 1,763,004 `delta` rows (which would have
been 692,796), 414 MB of pictures in 922 rows of the data service's copy, 214,577 `other` rows, of
them 82,314 of the two kinds. Made-up lines in these proportions went through the adapters, the
core and the writer of each version. In MB, for such 35 hours:

| | Before | Less written | And compressed |
|---|---|---|---|
| Pieces | 290 | 140 | 140 |
| Pictures | 1,250 | 840 | 320 |
| `other` rows but for the two kinds | 300 | 300 | 200 |
| The two kinds | 70 | 40 | 30 |
| The rest: tools, messages, thinking, and the frames around them | 1,090 | 1,090 | 620 |
| **The agents' files** | 3,000 | 2,400 | 1,300 |
| **The data service's copy** | 1,470 | 730 | 730 |
| Together in a day | 3.1 GB | 2.1 GB | 1.4 GB |

How much the rest is was not counted: it is what the other lines leave of the 3,000 MB. Its texts
were this repository's. Only an agent's new file is compressed, and no file that is there gets
smaller.

**Secrets.** A frame can carry what a tool printed, a file's content in a diff, an
account's name in a reply. That is already so of the output's mapped rows, and `raw`
adds no new kind of content, only the whole of it. The file stays what it was: local, in
a directory of mode 700, read through the same authorization as the output (section 7);
`raw` never leaves the machine but as the answer to a read of it, and the mapped rows go
to the data service as output ([services.md](services.md) 6.4, 8). **Of workriver's own tokens, what is known**: workriver writes the
agent's token to the harness in one place, the tool shell's environment of
`thread/start` and `thread/resume` (5.1), and what workriver writes is not a frame and
is not in `raw`. A tool that prints its environment puts `WORKRIVER_TOKEN` into a frame,
as it put it into the mapped rows before. **The replies do not give that configuration
back** (M4, 0.174.0: a made-up token set at a start and at a resume was in neither
reply and in no frame of the resumed app-server). **What every start does send**: a
`remoteControl/status/changed` with the machine's host name, and an `installationId`
that is a random id per Codex directory; both are in `raw`, in this file and nowhere
else.

The machine's own record, for a user's sweep and for the marker sweep of a dead
start (runtime.md 12.2), is `<data>/agents/machine.sqlite`. It is not the agent's file
and holds no entry: one table of the machine service's own actions, written by its sweep
alone, **with one row per id** (a unique index on `id` beside the table's key): an action
is found by its id alone, whatever start a request names (6.0, B4); a launch's id names
its start.

```sql
action(id TEXT NOT NULL, generation INTEGER NOT NULL,
       kind TEXT NOT NULL, target TEXT NOT NULL,     -- JSON: what was asked
       state TEXT NOT NULL,           -- accepted / possibly_issued / done
       outcome TEXT, seq INTEGER, at TEXT NOT NULL,
       PRIMARY KEY(id, generation))
```

In the same file the machine service's output sender alone writes
`stored(id TEXT NOT NULL PRIMARY KEY)`. The manager took the review's
proposal of a separate table created with `CREATE TABLE IF NOT EXISTS`,
so opening an existing record keeps its identity. Each `INSERT OR IGNORE`
names the launch id that covered the file (data.md 6.3). It stores no row
number and changes no action.

### 4.2 An entry's three states, and what is durable before what

An entry is to do, begun or ended ([delivery.md](delivery.md) section 4). **The file is
the truth about what was done to the harness.** The database is told of it by `entry`
(3.3); nothing compares the two (decision 179).

**A stored event row is decoded once, into the whole record its kind writes, or into nothing**
(`notice.rs`): a body that is not that record (torn, not an object, a field missing or of
another type, a number out of its range) is unreadable, and so is a row whose header is
not of its columns' types and ranges (`generation`, `turn`, `kind`, `at`, the body's
text): the page reader gives it as its place alone. A failure of the read itself
(SQLite's) is another thing, and stays an error. The notices sent live and the replay
come through that one decoding.
An unreadable row is evidence of nothing, and a position moves past it.

Each step is one committed transaction (so synced to disk) **before** the next begins:

| # | Step | Durable before |
|---|---|---|
| 1 | A delivery with no entry is read: its entry, to do | Anything is decided about it |
| 2 | **Begun**, with `generation` and `turn` (4.1) | **The first byte of it is written to the harness** |
| 3 | The write to the harness's input | — |
| 4 | Its evidence is read: ended, with the result and the reason, `generation` and `turn` as begun, and `what` cleared (decision 178); in the transaction of the output row that is the evidence, where a row is | The statement is sent |
| 5 | The statement, `entry` | — |

Steps 1 and 2 are stated too, after their commit. A message that goes from begun back to
to do (8.2) is one transaction and is stated the same way.

The crash points of README 9.1 item 23. **A sidecar that is killed** takes its harness
with it. The agent's next start opens the same file ([delivery.md](delivery.md) R7): a
to-do message goes on; a begun message or answer without evidence ends `unknown`, a begun
stop `effect`, a close of the start that is over `effect`; a to-do stop or
answer of the start that is over ends `not_done`; each is stated. **Of a start before it
a start reads the entries, the `launch` rows for the session asked
for, and for a resumed session the `launch` and `prompt` rows that say which guide
it has (5.1).** The events of a dead start are not judged;
`harness.json` and `launch.json` are records of processes and are read as before, and
which processes a dead start left is found by the marker alone (6.0). **The data service
or the connection lost while the sidecar lives**: it goes on, and when it is bound again
the `give` names every delivery that is not ended and the sidecar states each.

### 4.3 The event kinds **[one-way]**

The body is what the adapter makes of the harness's frames, in workriver's own terms: no
reader of the file's bodies knows a harness. The list may grow; a kind's meaning does not
change. The frame itself is beside the body, in `raw` (4.1).

| Kind | Body | Its notice |
|---|---|---|
| `launch` | `harness`, `version?`, `model?`, `session`, `resumed`, `guide?` (the hash of the session's recorded guide, 5.1), `pid`, `start` (null when it could not be read), `pgid`, `sid`, **`boot`** (2.4; absent when it could not be read) | — (the first `state` carries what X11 needs) |
| `state` | `state`; on the first after "up" also `session`, `runs_model?`, `runs_version?`, so that a replay gives the notice X11 needs. A model reported later goes in `runs_model` with the current state and turn | `state` |
| `prompt` | `id` (the delivery's), `text`, `guide?` (the hash of the guide put before the text, 5.1) | — |
| `message` | `item`, `text`, `phase?`, `questions?` (what the message asks without waiting, 5.5: each a `title` and its `options?`, which Codex gives as `null` for a question with no choices) | — |
| `delta` | `item`, `of`: what its text is a piece of (`message`: a message's or a plan's text; `reasoning`: a reasoning's; `output`: a tool's output, for Codex a command's or a file change's; `input`: a tool's input, for Claude a tool use's, as JSON), `text`: what was added since this item's last row, one piece or several joined (4.1) | — |
| `reasoning` | `item`, `text` | — |
| `tool` | `item`, `tool` (`command` / `file` / `mcp` / `web` / `other`), `phase` (`started` / `completed`), `title`, `input?`, `output?`, `pictures?`: the places of the pictures left to the frame (4.1), `exit?`, `diff?`: one unified text, each file under its own `---`/`+++` header (for Codex the adapter joins a file change's changes: an update's hunks, an added or deleted file's content as one hunk). `input` and `output` are what the harness gave, a text or not, but for a picture's bytes in `output` (4.1). For Codex an MCP call's `output` is its `result`, or its `error` when the result is null: a call that failed keeps why | — |
| `request` | `request`, `kind`, `item?`, `summary`, `cwd?` (where what it asks for runs, when the harness's frame says it, read by the adapter alone and never guessed: Codex's command approval's `cwd`, M1 and M13; its permissions request's, M15; a denied command's `action.cwd`, M20; none for Codex's file approval, M14, whose frame names none, or a question; none for Claude, whose `can_use_tool` names no directory, s4 and the SDK's `SDKControlPermissionRequest`; null when none), `why?`, `why_kind?`, `source?`, `options` (each `id`, `label?`, `payload`: the harness's own answer for it, kept as parsed: an integer beyond 64 bits comes back as a float, `serde_json` without `arbitrary_precision`, for both harnesses; no request measured has one) or `form` (the one that is not there is null), `native`: the whole request as the harness sent it, `expires?`: the time at which the sidecar settles it if nobody has answered (4.5; only a request with a time limit has it) | `pending_added` |
| `settled` | `request`, `how`. Which option was answered is not here: it is the answer's delivery, in the database | `pending_settled` |
| `turn` | `phase` (`started` / `ended`), `how?`, `why?` (`failed`, 3.3), `usage?`, `diff?` | `turn_ended`, for `ended` |
| `unusable` | `reason`, `text?`: the harness cannot be used now (8.2) | `unusable` (and `hello.unusable` while it holds) |
| `usable` | | `usable` |
| `notice` | `text`, `level`, `show`: whether the user must see it | `notice`, only where `show` is true |
| `compacted` | | `compacted` |
| `stopped` | `reason?`, `group`: what the end of the group's members left (2.8), `no_session?` (5B.2) | `stopped` |
| `closed` | `outcome` | `closed` |
| `other` | `native`: a frame the adapter has no kind for, whole: for Codex a reply to no call of its own with its result, an item of a kind it does not map with its method, a line that is not JSON as its text | — |
| `frame` | Empty (`{}`): a frame the adapter read and made no event of. The row is there for its `raw` (4.1). Two kinds are here by their exact names, since they tell a reader nothing and come often: Claude's `system` `thinking_tokens` and Codex's `turn/moderationMetadata`. Any kind the adapter does not know stays `other` | — |

The table says what is in the file, after the check of slice N2.1; a reader ignores a
field it does not know. Not yet written by N2.1's core, and N2.4's to add with the way
for the adapter to give them: `guide` in `launch` and in `prompt`, `usage` and `diff` in
`turn`, `expires` in `request`.

Any body may carry `source`: the harness's own sub-agent the frame came from. Rows of
`delta` are batched: the sidecar commits pending output rows at most every 100 ms, and the
pieces of one item that come within that time are joined (4.1); a row that has a notice, and
every step of an entry, is committed at once.

### 4.4 What the sidecar holds, and when it acts

The sidecar is one loop, one thread: it takes the next of a frame from its connection, a line
from the harness, a timer, the harness's exit. So "when it is read" is one place.
The two pipe readers share a channel with room for one line. When it fills they wait,
so the pipes slow the writer down. Output is drained when both readers have
finished and the loop has taken the last line, subject to the same forced end (6.1).
The harness's exit and receipts of writes use the loop's other channel.

**The core is a function of one input.** Everything of sections 3.5 and 4 (the entries,
turns, the cursor) is in a core that is called with one input (a frame of
its connection, a line of the harness, a timer, the harness's exit, a connection made or lost)
and returns what follows: the transactions to commit to the file, the bytes to write to
the harness, the frames to send, the timers to set, the processes to end. It reads no
clock and no socket itself. The process is the loop around it that performs these. So a
test can drive the real core one step at a time, in any order it chooses, and N1's
invariants test can hold it in the stand-in's place (14.1, N2.2).

**The sidecar holds its agent's entries, and it alone decides when each is carried out
and which first.** The condition of each kind, the order by the two numbers, what "free"
is and what is settled when the harness process is gone are
[delivery.md](delivery.md) R4 and section 5, and are not repeated here. What is the
sidecar's own:

- **It goes through its entries at every input, and at a timer of one minute** (decision
  177). Only its own hand changes an entry, so between two inputs there is nothing to
  find. The minute is for the one thing no event announces: that a harness which could
  not be used can be used again (8.2). **While that note stands, asking or trying happens
  at two moments only**: the minute's timer, and the arrival of a message (an entry made
  to do for an id the file did not have; a delivery repeated in a `give` is not an
  arrival). After a try that failed nothing is written before the next minute.
- **A delivery in a `give`** ([delivery.md](delivery.md) R3). No entry for its id: one is
  made, to do (4.2, step 1); made ended `unknown` if the `give` says `begun`; made ended
  `not_done`, `cannot_read`, if its `what` does not read as its kind (3.4). A delivery of a
  kind this sidecar does not know makes no entry (the file holds the kinds it knows): it is
  stated ended `not_done`, `cannot_read`, each time it is given (3.2). An
  entry for its id: it stays, and takes `void` from the delivery and nothing else. Each
  delivery of the `give` is then stated (`entry`, 3.3) as its entry now is.
- **A message that is to do and void ends `taken_back`** ([delivery.md](delivery.md) R3),
  at the one place the core chooses what to begin (the look at the end of every step),
  however it came to be so: given void, taken back while to do, or put back to do after
  a take-back that came while it was begun. It is never begun again.
- **A message is begun in the step that judged the agent free, or its running turn one that
  takes a message it asked for** ([delivery.md](delivery.md) section 5): the judgement and the
  write come from one call of the core, and nothing is read between them. One message is
  begun at a time; the others stay to do, across a close and across the harness's death
  too. (A turn the harness begins by itself at that instant is the harness's to join,
  5.3.)
- **A message that is begun has no time limit** (decision 87). It stays begun until an
  event ends it, and the page shows for how long
  ([delivery.md](delivery.md) section 9):

  | The event | The entry |
  |---|---|
  | The model's first output that is this prompt's (5.2) | Ended, `effect`, with the turn |
  | Its turn ends, and the model gave no output for it | Ended, `not_done`, `no_output` |
  | The same, and the end is "cannot be used now" | To do again; the note is set (8.2) |
  | The harness answers the write with an error its adapter recognizes as "cannot be used now" | The same: to do again; the note is set |
  | The harness answers the write with any other error | Ended, `not_done`, `refused`; the error is a `notice` event |
  | The harness dies, or a close ends it, before any of these | Ended, `unknown` |
  | The sidecar dies | The agent's next start ends it `unknown` (4.2) |

  The harness's echo and the end of the call that wrote the prompt are read (5.2): they
  name the entry's turn and end nothing. **The message's harness turn is the one its own
  frames name**: the harness's answer to its write that names a turn, or its echo, which
  carries the entry's id, whichever comes first (when the prompt joins a turn the harness
  started by itself, that turn, 5.3). A turn the harness announces meanwhile, by its word
  that a turn started, is not the message's. Each row of the table is of that turn: the
  model's output, the end and the "cannot be used now" of any other harness turn end
  nothing of the message. **A message no frame of its own names** has no turn: of the
  table only the write's error, the harness's death and a close end it.
  **The Codex adapter relies on the order Codex sends**, measured on 0.174.0 (T2 and T7 on
  the real binary, five runs each, 2026-12-09): the reply to `turn/start` first, then
  `turn/started`, then the echo (the `userMessage` item, `item/started` and
  `item/completed`), then `turn/completed`, each naming the turn the reply named, for a
  turn the prompt starts (a prompt that joins a running turn, 5.3, is named in that turn).
  So the message's own frame names its turn before that turn shows anything. **A message whose
  turn showed something before a frame of its own named it is not handled**: what the turn
  showed then (the model's output, its "cannot be used now", its end) is of no message, and
  the message stays begun until the harness dies or a close ends it. T2 and T7 assert the
  order, so a Codex that changes it fails there, at the upgrade.
  **A stop does not end it** (decision 137). While the harness has not answered a prompt
  it has most likely received it and runs it, so a stop that wrote nothing would not be
  true. Such a stop stays to do until the harness names its turn (4.5). **If the harness
  never answers, the stop stays to do and the message begun; the way out is the close.**
  A harness that hangs is not detected here. **The reply "no active turn to interrupt"
  says nothing of a message** either: it proves the interrupt's write (5.2).
- **A stop** is 4.5, **an answer** 5.5. **A close** is begun when it is read, whatever is
  under way (6.1).
- **`unknown` is an end like every other**: evidence that comes after it changes nothing.
- **Not connected**, the sidecar goes on with the entries it has. What it could not
  state is stated when the next `give` names the delivery.
### 4.5 Turns, as the sidecar counts them **[one-way]** for the meaning

`agent.turn`, a delivery's `turn` and a stop's target are stored, so what a turn *is* must
not change later. It is the sidecar's count, not the harness's:

- **A turn is a span of activity.** "Nothing under way" is: no harness turn runs, no
  request is open, and no message is begun and without its result (which the end of
  its turn gives at the latest). A span begins when
  the sidecar leaves that: it writes a prompt; the harness reports a turn started by
  itself; or a request arrives outside any harness turn (N0: an approval 27 s after
  `result`). It ends when nothing is under way again. The count goes up by one at each
  beginning; each start of the agent begins at 0, so an entry names its turn with the
  start it is of (4.1). (A span begins at the write, not at the harness's
  word that its turn started, because the agent is busy from the write on: it is
  `working`, it is not free, and the page shows the turn and the message it is held
  at. That a span runs does not say that it can be stopped: below.)
- State: `blocked` while a request the harness waits on is open (not one that holds
  nothing);
  else `working` while anything else is
  under way; else `idle`. A change is a `state` event. That the harness cannot be used
  now (8.2) is not a state: the agent is `idle`, with that note beside it.
- **A stop is begun only when it can be carried out** (decision 137:
  «sidecar接受停止 不应该是先扣下来 agent回复收到，sidercar执行停止吗»). The condition is
  [delivery.md](delivery.md) section 5's: the turn it names runs, and there is something
  in that span the sidecar can interrupt now.

  | The span the stop names | The stop |
  |---|---|
  | **Runs, and holds a harness turn that the harness has named** (the adapter gave the fact "the harness's turn, by its id": for Codex the turn id is known, so `turn/interrupt` can be written, 5.2) | Begun at once: the interrupt is marked and written |
  | Runs; a prompt was written and the harness has not named a turn for it yet | Stays to do. When the harness names its turn it is begun |
  | Runs with open requests only: the harness turn they came in has ended, or they came outside one (N0) | Stays to do. The span ends when the requests settle, and the stop is then `not_done`, `turn_ended`: nothing reached the turn. The user answers the request, or closes |
  | Is not the running span, or is of a start that is over | `not_done`, `turn_ended` |

  A span that cannot be stopped yet is still a span: the agent is `working` and not free.
  **The core judges from one fact it already keeps, "a harness turn runs, by its id"**;
  the adapter's part is to give that fact at the first frame of the harness that carries
  the id (5.2). Whether a harness can end a span that holds no harness turn is its
  adapter's to state (section 10); no adapter of N2 can.
- **A stop that is begun is carried out by the adapter**: the core hands it the span and
  the harness turn that runs in it, and the adapter writes the interrupt, in the
  harness's own way. **Its entry ends `effect` at the first of two: the interrupt's write
  is done (`Written`, 14.1.3), or the span has ended** (the user's decision of
  2026-12-06). Nothing is concluded about why the span ended. A span has one interrupt:
  a stop of a span whose interrupt is under way joins it, begun with no second write, and
  ends with the first by the same evidence; once that evidence came, a stop of the span is
  `effect` at once. **A stop settles no message**
  (4.4): a message of the span that is begun and without evidence stays so.
- **A span's end names no delivery but the message that began it**, and only when no
  output of the model ended that entry before: it ends `not_done`, `no_output`, or is to
  do again when the end is "cannot be used now" (4.4). An entry's `turn` is the span its evidence came in. An
  ended span holds nothing: output after it is no message's evidence.
- `how`: `interrupted` when a stop is what ended the span, that is, its last harness
  turn ended so; else `finished` (a
  failed harness turn too, with `why` (3.3): its error is a `notice` event). **`unknown` when the span was
  open as the harness died or a close ended it**: nothing shows how it would have ended,
  and what was begun in it is settled as for any harness process that is gone (4.4).
- So "an approval or its resolution after the turn's end" is inside a turn: a request
  still open when the harness's own turn ends keeps the span `blocked` until it settles,
  and a request that arrives later opens a new span.
- **A request that holds nothing** (decision 92; the first is `denied`, 5.5). Every request
  above is one the harness waits on. The adapter may also open a request that nobody
  waits on: an offer to the user, which the harness does not stop for. The adapter says
  so with the fact; the core does not read `kind`. Such a request is open and is in
  `pending_added` like any other, takes one answer and settles like
  any other, and **is left out of everything above**: it does not make "something under
  way", the state is not `blocked` for it, it opens no span and keeps none open, it
  holds no prompt back, and a stop of a span does not touch it. Its `turn` is the span it arrived in, or the last one when none is
  open. It ends with its answer, with what the adapter says of it, **at its time
  limit**, or `gone` with its start. This adds no meaning to a turn that was there
  before: no request of this sort existed.
  **The time limit** (decision 100). The adapter may give such a request a limit with
  the fact (`expires`, section 10). The core writes the time into the `request` row
  (`expires`: the row's `at` plus the limit) and returns one timer for it. **The limit
  is that instant; the timer only wakes the core.** Before it handles any input, the
  core compares the input's time with the instant of every open request: **if the
  instant is not after that time, and no answer to the request is begun and without its result**, the
  core settles it: a `settled` row with `withdrawn`, its notice, and nothing written to
  the harness. So an answer read after the instant finds the request ended, `hello`
  does not list it and comes after the commit of that `settled` row (its `head`
  includes it, 3.3), and the order in which the loop sees an answer and the timer
  decides nothing. The loop counts every timer from the time it gave the core with the
  input that asked for it, not from when it performs the effect; a timer that comes
  before its instant asks again for what is left. If an answer was begun and has no
  result yet, the limit does nothing and that answer's result settles the request,
  as it would have (5.5). A request that holds
  (every other one) has no limit and gets none: the harness waits on it. N2.1's core had no such request (every open one held); it
  was added by N2.4's second commit (`Asked.holds`, `Asked.expires`, 14.1.3). No frame, no row of the file and no step of the
  record changes for it.

## 5. The Codex adapter

Code that knows Codex is `workriver-sidecar`'s `adapter/codex` and nowhere else. The
adapter turns requests into frames and frames into facts; the core (section 4) owns the
record, the turns, the situation and the notices.

### 5.1 Launch and handshake

- `<harness_path> app-server --listen stdio://`. Newline-delimited JSON. Nothing of an
  agent is in the arguments.
- `initialize` with `clientInfo {name: "workriver", version}` and
  `capabilities {experimentalApi: true}`; then `initialized`. (It is the handshake
  every use case but one ran with. The decisions a request offers,
  `availableDecisions`, come without it too: M1.) The reply has no protocol
  version (measured): **nothing can be checked at the handshake but that it answers.** The
  version is taken from `userAgent` when it parses, else not reported.
- `resume` set: `thread/resume {threadId, cwd, model?, developerInstructions?, excludeTurns:
  true}` (measured: the same thread comes back with no turns in the reply; a thread of 128
  turns resumed in about 0.1 s). If it fails, or with no `resume`: `thread/start {cwd,
  model?, …}`. "Up" is the reply: `session` is the thread id, `runs_model` the model it
  names. A resume that fell back to a new thread is "up" with the new session and
  `resumed: false` in `launch`.
  **A resume that names a model runs that one; one that names none goes on with the model
  the thread last ran**, not the configuration's (M23, 0.179.0). Claude does the same with
  `--resume` and `--model` (S15, 2.1.354).
- **For every harness, a session created here is fresh until the file shows that
  the harness took input.** A `launch` naming it with `resumed: false` shows it
  was created here. The manager chose the same rule for every file. In any
  generation whose `launch` names the session, a prompt entry proves input
  when it ends `effect` (the first model output) or `not_done` with `no_output`
  (the turn ended after the matching echo without model output). A `prompt`
  row precedes the write. A refusal, `unknown` and the echo alone prove
  nothing about whether the session can be resumed. Claude can report
  `started` before its session file exists (5B.2).
  For a fresh session (`Loaded.fresh`), `host::resumable` clears `resume` before
  making the core and adapter. The harness starts a new session and "up" says
  `resumed: false`. For Codex this skips a resume that could itself fall back
  to a new thread. Claude can also report a missing session after this check.
  Its fallback needs a new process (5B.2).
- **A `thread/start` that Codex refuses is the launch's failure, and its reason is
  Codex's own message, whole** (`Failed {reason}`, section 10; 2.7 shows a failed
  launch with its reason). **Whatever the error is**: the adapter forwards Codex's
  message and reads nothing out of it. Two such refusals were seen, as examples and
  not as a rule about configurations: in two measuring runs whose temporary
  `config.toml` selected a profile (`profile = …`), 0.174.0 answered `thread/start`
  with -32600, "failed to load configuration: legacy profile = "…" config is no longer
  supported; use --profile … with ….config.toml instead". Those two runs have no
  checked point (not triggered, baseline only), so this file does not say that every
  configuration with a profile is refused. workriver changes no file of the
  user's and reads one value of one (the question feature, 14.1.3); he reads Codex's sentence on the failed start.
  **Directory trust** (the user, 2026-12-28): when workriver starts Codex, let
  Codex automatically mark the working directory as trusted. Codex itself writes
  the entry in the user's `~/.codex/config.toml`.
- **The tool shell's environment** is set on both calls: `config.shell_environment_policy`
  with `WORKRIVER_TOKEN`, `WORKRIVER_AGENT`, `WORKRIVER_HOME`, `WORKRIVER_PORT` and `PATH`
  in its `set`. Measured: a user configuration that drops `WORKRIVER_*` and replaces the
  PATH loses all five without it, and has all five with it, at a start and at a resume.
  **A shell's own start-up file wins over it** (measured in N2.0: a value set at the
  thread's start reached a clean zsh; a start-up file that every zsh reads and that sets
  the same variable replaced it, in a login shell and in one that is not). So a user whose
  start-up file sets `PATH` outright, or one of the four names, has that value in the
  agent's shell: the stated limit, and `harness check` runs a real tool and compares the
  five. The use cases hold the five at a start and at a resume, with Codex's own folder
  put before the `PATH` given (M19). Not verified: managed defaults and enforced
  requirements on a managed device (this machine has none).
- **The mechanism guide** for the agent's role (embedded in the binary) tells the agent to
  run `workriver brief` when it has no memory of its work. How it reaches the model:

  | The session | The guide |
  |---|---|
  | A new thread | `developerInstructions` of `thread/start` (M10: the first request to the model carries it as a developer message). The `launch` event records which guide that was (`guide`: its hash) |
  | A resumed thread whose recorded guide is this binary's | Nothing goes before a prompt: the thread has it |
  | A resumed thread whose recorded guide is another, or is not recorded (the binary was upgraded; the file was lost) | **Not `thread/resume`'s `developerInstructions` alone**: before a compaction the field is accepted and does not reach the model; the thread's own stay (M10, 0.174.0, as on 0.172.0). While the session's recorded guide differs, the adapter prepends this binary's guide to the next prompt it writes. The delivery's text follows unchanged (chat.md 3.2). The `prompt` event carries the hash in `guide`. Only that message's `effect` makes the hash the session's recorded guide. A message that is to do again, or ends otherwise, leaves it, and the next one written carries the guide again |

  Every resume also gives this binary's guide, as `developerInstructions` of
  `thread/resume`, for after the thread's next automatic compaction. Until then the thread
  keeps the instructions it has: the start's, or those an earlier compaction put in their
  place. From then on every request has the resume's, or none if the resume gave none (M24,
  on 0.179.0 alone. That a later resume finds an earlier one's in place after a compaction
  was seen in a trace on 0.179.0; no use case holds it).

  Nothing is written to the agent that is not a delivery, but for the sentence after a
  compaction (5.4): the head rides on one.
- **Every agent is started and resumed under one approval mode, `auto`** (the user's
  decision of 2026-12-06: «这一版做成只支持auto»). The mode is no field of a launch, no
  setting of a project or a machine and no control of the page, and a resume gives the
  same parameters as a start. They are parameters of both calls (measured: both accept
  them): `sandbox: "workspace-write"`, `approvalPolicy: "on-request"`,
  `approvalsReviewer: "auto_review"`. Codex's automatic review
  decides, and nothing of it waits for the user; what it approves runs; **what it denies
  becomes a card with one action, "approve one retry"** (5.5, `denied`), open for 1
  minute and then settled as declined (decision 100); a review that gives no answer in
  90 s is a notice and nothing else. A request of the harness that reaches the client
  all the same (5.5) is shown and answered as 5.5 has it.
- **Nothing reads the version.** It is taken from the handshake, recorded and shown;
  a start is not refused for it and no branch of the adapter asks it (14.1.3, "The
  version": decision 161's gate was lifted by the user with the decision of 2026-12-06 on answers).

**Answered by the use cases** (0.174.0): 14.1.3 has the table, case by case, and each
finding is written into this file where it belongs. The two tables that follow are the
earlier evidence, of 0.172.0, kept as the record of how the design came to be; **where
a use case says otherwise, the use case holds** (`availableDecisions`; `processId`;
what an error reply does; a question; the marker on an MCP server of the user's
configuration at a resume; two requests at once).

**Answered by the evidence check** (codex 0.172.0, the binary installed then, and its generated
schemas), and written into this file where each belongs:

| Question | Answer | Where |
|---|---|---|
| Can a start and a resume set the tool shell's environment? | Yes, for an ordinary local configuration | Above |
| Developer instructions on both calls? | Both accept them; only a start delivers them. Learnt later, on 0.179.0 alone: a resume's reach the model after the thread's next automatic compaction (M24) | Above |
| `excludeTurns`, and how long a start and a resume take | It exists. Fresh process to the start's reply: about 40 to 50 ms; to a resume's reply of a 128-turn thread: about 70 to 110 ms (local, warm caches, small turns) | Above; the sidecar has no limit of its own on it (2.4) |
| Does Codex start a turn with no `turn/start` of ours? | Yes: with a goal set on the thread it did. Not shown for an ordinary idle thread | 5.3, 5.4 |
| Is `serverRequest/resolved` before `turn/completed` proof that the answer was taken? | **No**: in 4 of 8 races of an answer against an interrupt the frames came in that order while Codex logged that the request was cancelled before it received a response | 5.5: the frame says the request is over, and no record says more |
| The marker read back by the system on macOS | A child of the tool shell: read (`KERN_PROCARGS2`). The tool shell itself: withheld. An MCP server: **no marker by default** | 6.1, 6.2 |

**Answered by slice N2.0** (the binary installed then, 0.172.0, and its generated schema,
`codex app-server generate-json-schema --experimental`). "Not verified" is the spike's own
word and stays one here: nothing below it may be built on.

| Question | Measured | What follows, and where |
|---|---|---|
| Every kind of request the app-server can send its client | The schema declares ten. Six were sent in real turns: the three approvals, a model's question to the user, an MCP server's form, a call of a tool the client registered. Four are in the schema only: a token refresh, an attestation, the two legacy approvals | 5.5 lists the ten and what the adapter does with each. **Not verified**: the command request's subtypes `writeStdin` and the managed `humanCommand`; the legacy options; an MCP request in a mode other than the standard form |
| The session, the process group and the readability of the environment of Codex's tool shells and of its MCP servers | Two launches, the same in both. app-server leads its own group and session (2.4). **The tool shell is its child and leads another group and another session, and its environment is withheld.** The tool's own process is the shell's child, in the shell's group and session, its marker read. An stdio MCP server is app-server's child, leads a group of its own **in the harness's session**; its environment is read and has no marker | Of these three the group reaches none, the session the MCP server alone, the marker the tool's process alone. Neither the session nor the marker finds the tool shell. 6.1 adds the parent relation, read while the harness lives. **Not verified**: a real close (no process was signalled), other MCP executables, other versions, Linux |
| Can the start's configuration give the marker to an MCP server without touching the user's configuration? | Yes, for a server whose configuration at the thread's start forwards the variable: absent without it, present with it, by the server's own report and by the kernel's read | 6.2. **Not verified**: a server of the user's existing configuration, a resume or a reconnect, a remote MCP server, another transport |
| When a turn fails at once (the 429), is there still a `userMessage` echo? | Yes: both `userMessage` notifications carried the prompt's id, before the usage error and the failed turn | The echo says that Codex read the prompt, not that it ran it: it does not end a message (5.2). Whether the prompt stays in the session after such a turn is to be measured ([delivery.md](delivery.md) section 10) |
| Besides an interrupt, what can resolve a server request before its response while the turn continues? | For the three approvals, nothing seen: each stayed open through 105 s of silence, through the automatic review's 90 s and through a steer of its turn, and resolved only after an interrupt. **An MCP server withdrew its own form**: its tool returned, the turn completed, and `serverRequest/resolved` came after the turn's end. A model's question waited 30 s unanswered; its frame had `isBlocking: false` and `autoResolutionMs: null` | 5.5: a request is over at its `resolved`, whoever ended it. **Not verified**: that nothing but an interrupt withdraws one of the three (none seen is not proof of none) |
| Does `account/rateLimits/updated` arrive for a signed-in account while no turn runs? | None in 60 s before and in 60 s after one live turn; two during it | 8.2: while idle only a read says it. **Not verified**: a push at a reset, or after use from another client |
| Does a refusal by Codex's own automatic review come to the client as a request a person can answer? | **No.** A review-started notification, `item/autoApprovalReview/completed` with `denied`, then the command `declined`; the turn went on. With the reviewer silent: `timedOut` after 90 s, the command failed with no exit code, the turn completed. No request in either. Under `ask` the command request stayed open through 105 s of silence. A human approval timeout is unverified | A denial is a `denied` card and a timeout a `notice` (decision 92; 5.5). The reviewer was scripted. **Not verified**: a live reviewer refusing a real action. The client's `thread/approveGuardianDeniedAction` was measured after N2.0, by the retry probe (5.5) |
| Managed settings and a shell's start-up files against the environment set above | A start-up file wins (above). No managed requirement on this machine | Above. **Not verified**: a managed device |

### 5.2 The mapping

| The entry | Written | Evidence | The entry ends |
|---|---|---|---|
| A message | `turn/start {threadId, input: [{type: "text", text}], clientUserMessageId: <the delivery's id>}` | **The model's first output** ([delivery.md](delivery.md) section 5; decision 180). In that harness turn after the write, the adapter gives `ModelOutput` at `item/started` for `agentMessage`, `plan`, `reasoning`, `commandExecution`, `fileChange`, `mcpToolCall` and `dynamicToolCall` (X1). Codex reports two model tool calls only as requests to the user. For `item/tool/requestUserInput` and `item/permissions/requestApproval` with a nonempty `turnId`, the adapter gives `ModelOutput` for that turn before it reports the request or refuses a question it cannot show (Q2, M15, X3, R3). A command or file approval adds no output of its own (M13, M14), nor does a card for an automatic denial. The core takes only the first output in the message's turn and ends the message once. The echo (`item/started` or `item/completed` of a `userMessage` whose `clientId` is the id) and the success reply to `turn/start` name the harness turn as the message's (the adapter's facts `Echo` and `Accepted`, with the entry) and end nothing; `turn/started` names no message's turn | `effect`, with the turn. An error reply to `turn/start`: `not_done`, `refused`, with the error as a `notice` event; one the adapter recognizes as "cannot be used now": to do again (8.2). `turn/completed` of the turn it started before any model output: `not_done`, `no_output`; to do again when that turn failed "cannot be used now" (8.2). No time limit (4.4) |
| A stop | **Begun only for a harness turn the harness has named** (4.5; decision 137): `turn/interrupt {threadId, turnId}` (Codex ends that turn's open requests itself). The adapter gives the fact "the harness's turn, by its id" at the first frame that carries the id: the `turn/started` notification, the success reply to `turn/start`, or the echo, whichever is read first, **once per id** (the reply after its turn has ended must not make it run again). Before that there is no id to write and the stop stays to do | The interrupt's write is done, or the turn has ended. Not the reply: `{}` and "no active turn to interrupt" both prove the write and nothing more | `effect`. A stop of a turn whose interrupt is under way: begun, no second write, `effect` with the first by the same evidence; once that came, `effect` at once. The turn ended before the stop was begun: `not_done`, `turn_ended` |
| An answer | The request is open: the JSON-RPC result for the harness's request id, built from the option named (5.5) | **The write done** (5.5): the answer is a reply, and a reply has none. It says that workriver's part is done, not what Codex did with the answer | 5.5's table |
| A close | Nothing: the input is closed and the processes are signalled (6.1) | The processes are gone | `effect` |

**Commands that run on after their turn** (3.3's `background`). Codex gives no list of them.
The adapter keeps each `commandExecution` item of its own thread from `item/started` until
`item/completed` of the same id, in the order they started. The item completes when the
command ends, in whatever turn or in none, and an interrupt does not end the command (M25). A
sub-agent's commands are not taken (below).
The text is `commandActions[0].command` when there is exactly one action, else `command`. An
id that is no string of at most 128 bytes is not kept (the longest measured has 41), and of
more than 256 open commands the oldest is dropped (Codex runs 64 at most). Had an item no end,
its command would be shown until the agent's next start; every end measured completes it.

**A sub-agent's frames are not our turn's.** The frames of a sub-agent the model opened come
over the same connection, each under the sub-agent's own `threadId` (M26). The adapter looks
at it once, as a frame comes in. A frame of another thread than ours starts, ends and names no
turn of ours, and nothing in it is said of ours: no usage, diff, error, compaction, echo, model
output or background command. Its items and deltas are rows like ours. A request of it opens,
blocks and is answered like ours, since Codex waits for it, but it names no harness turn (4.5):
the end of the sub-agent's turn is not read. So the agent is idle at its own turn's end while a
sub-agent works on, and a stop ends our turn and not the sub-agent's (M26). A frame that names
no thread, or comes before "up", is read as ours.

### 5.3 One effect, and which prompt goes into a running turn

Measured: Codex echoes the id and keeps it in history, **and does not deduplicate**:
the same `turn/start` sent twice ran two turns. And a `turn/start` while a turn runs
**joins that turn** (the reply names the running turn's id).

- **A begun message is not written again** ([delivery.md](delivery.md) R5), but the one
  whose turn Codex itself failed as "cannot be used now" (8.2). One effect rests on the
  entry alone: it is begun in the file before the write, and whoever opens the file
  finds it (4.2).
- **"Not written while a turn runs or a request is open" is the sidecar's own "free"**
  (4.4), from its own view: the `turn/started` and `turn/completed` it has read, the
  requests it holds open, and the message it has begun and not yet seen ended. Codex is
  never asked to refuse.
- **A message the agent asked for is written into its running turn**
  ([delivery.md](delivery.md) section 5): the same `turn/start`, which joins it. Measured on
  0.179.0 (M22, T13): it is in the model's next request. Codex asks that at once, dropping
  what the model had not said yet, as when the user answers in Codex's own terminal; a
  `clock.sleep` ends for it; a running command goes on to its end first.
- **Its evidence begins at its echo**, not at the reply. The reply comes at once, while the
  turn still carries out what the model asked for before: a second command of that answer
  starts between the two (T13). Codex echoes the message when it takes it into the next
  request, after all the one before said, so the model's first output after the echo is
  `effect`. A turn that ends before the echo ends the message `no_output` (5.2).
- Only the Codex adapter gives a question that is not waited for (5.5), so no other harness is
  given such a message.
- **The second thing put into a running turn is no message**: the sentence after a compaction
  (5.4).
- **The race that is left**: the harness starts a turn by itself between the sidecar's
  check and its write (measured: it can, with a goal set on the thread), and the prompt
  joins it. Then the frames name a turn that was already running. The entry ends
  `effect` with that turn, like any other, at the model's first output after the
  write (5.2). Nothing is written twice.

### 5.4 A turn the harness starts by itself; the turn's end

A `turn/started` with no prompt of ours pending opens a span in which nothing of ours
was begun (4.5). The agent is not free (4.4). `turn/completed` gives the status
(`completed`, `interrupted`, `failed`). **It carries no token usage** (its schema has no
such field): usage comes in `thread/tokenUsage/updated`, which names the thread and the
turn. The adapter keeps the last one read for each harness turn and puts it into the
`turn` event when that turn ends.

**Context compaction.** In `codex_real`'s `compaction_at_the_automatic_limit`,
Codex 0.179.0 reported automatic compaction as `item/started` then `item/completed`
of a `contextCompaction` item, with no `thread/compacted`. Its generated schema
(`v2/ContextCompactedNotification.json`) explicitly deprecates `thread/compacted` in
favour of the item. Both forms require `threadId` and `turnId`. Only the item has
`item.id`. The adapter takes the completed item and still accepts the legacy
notification. The item's start gives no fact. Neither stage gives `ModelOutput` or
an `other` row.

The manager ruled that the two forms pair one for one within a thread and turn.
The adapter keeps one balance per pair of ids, reading a missing id as the empty
string. A completed item adds one and gives `Compacted` if the balance is then
positive. A legacy notification subtracts one and gives it if the balance is then
negative. The first report counts at once, both forms of one compaction count
once in either order, and two reports of the same form count twice. The balance
expires at `turn/completed`; one under a missing id never expires, so such reports,
which neither form allows, pair across turns. The protocol cannot distinguish a
duplicate from two different compactions in one turn reported one in each form.
The manager accepted counting those two as one because an undercount in a case
nobody has seen is preferable to a double count.

**The sentence after a compaction.** A session goes on with a summary, and holds of its
brief only what the summary does. So the adapter has one fixed sentence put into the turn
that goes on. It is one constant (`COMPACTED` in `adapter/mod.rs`), the same on every
harness and for every role, and names nothing a blind worker may not know:

```
Your context was compacted. Before you go on, run `workriver brief`: what it says holds now, not what the summary kept of it.
```

It is a reminder and no delivery: no entry, no message in a channel, no turn of its own, no
evidence of a message's effect. Nothing is built on its coming before the agent's next act.
Claude Code is given it by a hook (5B.1). Codex skips a hook the user has not trusted, also
one given for one process, so its adapter writes it:

- **One `turn/steer {threadId, expectedTurnId, input}` at each `Compacted` fact**, naming the
  turn of the report that gave it. So the two forms of one compaction give one sentence. On
  0.179.0 the fact comes when the `contextCompaction` item completes.
- **A sub-agent's compaction gives none.** A frame of another thread than ours is told apart as
  it comes in (5.2), so neither form of it gives a `Compacted`.
- **Its echo is passed over**: a `userMessage` with no id of ours ends no message and is no
  evidence, and its frame is kept. The success reply gives nothing.
- **A refusal changes nothing, and nothing is written again.** Once the turn has ended Codex
  refuses it ("no active turn to steer"), so it starts no turn.
- **No order is claimed.** On 0.179.0 (T14), for a compaction before the turn's first request
  and for one between two commands, in a thread started and in one resumed, the sentence is
  in a later request of the same turn, not always in the first after the compaction: that one
  may be under way when the sentence is written. Then the agent can run one more command, or end
  the turn with a short answer, before it has seen the sentence.

None comes when Codex compacts with no turn running, or when the turn ends before it is
written. The guide still says to run `workriver brief` when the agent has no memory of its
work.

A scripted model shows that the sentence arrives, not that a model then follows it. That was
tried once on each harness, with a small made-up task. Claude Code 2.1.354 with claude-opus-5-6
ran `workriver brief` as its very next action after each of 3 automatic compactions; Codex
0.179.0 with gpt-6.3-astra ran it as its next command after each of 2. Both then followed a rule
that had been added while they worked. One run each: it shows that they can, not that they always
will.

Turned down: the sentence **with the next message**, for an automatic compaction comes in a
turn, often a worker's only one, and that turn would go on without it; **a message of the
service**, which waits for the turn's end too, and is a turn and a row in the channel for each
compaction; **the rules themselves**, for the process that holds the agent knows no records and
would have to keep a second copy.

### 5.5 Approvals

The three approval kinds. Each has `threadId`, `turnId`, `itemId`; the
harness's own request id is reused across launches, so **the request's id in workriver is
the `seq` of its `request` event** **[one-way]** (it is in `approval.request`).

| Codex's request | `kind` | Options offered | The answer written |
|---|---|---|---|
| `item/commandExecution/requestApproval` | `command` | The request's `availableDecisions`, as it lists them. The list comes with `experimentalApi` set and without it (M1). 0.174.0, for a command the sandbox sends for approval: `accept`, an exec-policy amendment object, `cancel`, and **neither `decline` nor `acceptForSession`** (M13). Absent or null (not seen on 0.174.0; the schema's word alone): the four of a file; there and not a list: refused (below) | `{decision: <the option's payload, as it came>}` |
| `item/fileChange/requestApproval` | `file` | `accept`, `acceptForSession`, `decline`, `cancel` (each answered once, M14). The diff is stored once, in the `tool` row of the `fileChange` item the request names (its `item`); nothing of it is added to the `request` row or to `pending_added`. The card reads it with the request (R11, page.md 8.3): the latest `tool` row of that item in the request's start, one row by the file's item index | `{decision: …}` |
| `item/permissions/requestApproval` | `permissions` | `grant_turn`, `grant_session` (the permissions asked, with that scope), `deny` (M15). It comes only with Codex's `features.request_permissions_tool` set, which workriver does not set: a user's own configuration may | `{permissions: <asked>, scope}`; deny is `{permissions: {}, scope: "turn"}` |
| Claude's `can_use_tool` (5B.7) | `tool` | `accept`, `decline`, `cancel` (s4) | Claude's own `PermissionResult` (5B.7) |

- The request is kept whole (`native`) and shown as it is; what the options are is what
  Codex offers (the user's decision of 2026-11-29). **An option's `id` is workriver's
  name for it and the page writes its text** (3.3): `accept`, `accept_session`, `decline`,
  `cancel`, `amend_exec_policy`, `amend_network_allow`, `amend_network_deny`, `grant_turn`,
  `grant_session`, `deny`, and `approve_retry` (the one option of a `denied` card, below).
  **An option's `id` says what its payload does**, because the page words an option by its
  id alone: a network amendment (the schema's "a persistent network policy rule
  (allow/deny) for this host") is `amend_network_` and the action its payload carries,
  `allow` or `deny`, so that a deny is never worded as an allow. 0.174.0's own list
  offers at most the allow (codex-rs/protocol/src/approvals.rs at rust-v0.174.0 and,
  unchanged, at rust-v0.179.0, `default_available_decisions`), and no case triggered one
  (M16). **A list the card cannot show as it is, is malformed**: two options of one id (the
  schema puts no rule
  on the list against it), an amendment whose action is neither of the two, or an
  `availableDecisions` that is there and neither a list nor null (the schema's
  `["array", "null"]`; absent or null, the card offers a file's four). **A command request
  with no command** (absent, not a string, or empty) is refused the same way: its card would
  be an empty box with "accept" on it. Such a request is
  refused at the adapter as below: an error reply, its frame an `other` event and a
  notice; no card. A frame with a method and an id that is neither a string nor an
  integer of int64 (the schema's `RequestId`) is no request: nothing can address a reply
  to it, so it is an `other` event, and nothing is written.
  What an amendment would change is its payload, shown as it came. A decision the adapter
  has no id for is offered with Codex's own text as its `label`, **and its `id` is
  `other:<n>`**, n counting the options of that request that have no id of ours, from 1,
  in the order the harness offered them **[one-way]** (the id is stored in the request
  and comes back in the answer). It means nothing outside its request.
- **A command's card has no "decline" on 0.174.0, because Codex offers none** (M13). By
  the decision above the card offers what the request lists, so it has three actions:
  run it, run it and allow that kind of command from now on (the amendment, shown with
  its payload), and `cancel`. **`cancel` is not a decline: it stops the turn.** In the one case
  that answered it (M13) the turn ended `interrupted` and the command's item ended
  `declined` with no output. The page's text for the action says that it stops the turn
  (the i18n dictionaries; N2.5), and the record of such an answer says "answered:
  stop the turn", as of any answer (the tables below). Nothing is built to make a decline that Codex did not
  offer: an option it did not list was answered by no case (`decline` and
  `acceptForSession` of a command: not triggered, baseline only). What the user is told
  is OPEN 22 (14.1.3).
- **Every kind of request there is** (N2.0: the ten of the generated schema; what an
  error reply does is M8, on 0.174.0), and what the adapter does with each:

  | Codex's request | Arrives | The adapter |
  |---|---|---|
  | The three approvals above | Commands and files in scripted turns of the cases; permissions with its feature set | Supported |
  | `item/tool/requestUserInput`: the model asks the user (questions, each with an id, a text, choices, "other", "secret") | **Only with Codex's question feature on** (`default_mode_request_user_input`; off by default, Q0). workriver does not turn it on (decision 164); a user's own configuration may. With it off the model's call is answered by Codex itself, "request_user_input is unavailable in Default mode", and nothing reaches a client | **A card answered on the page** (the user's decision 91): a request of kind `question` with a `form` (below). One whose frame marks a question secret is refused |
  | `mcpServer/elicitation/request`: an MCP server asks (a form by a schema of its own; four further modes in the schema) | When a server of the user's configuration asks | **Refused for now** (decision 91), with the server's own word for it: `{action: "decline"}` (M8: the server got the decline; an error reply reached it as a decline too) |
  | `item/tool/call`: a call of a tool the client registered | Only for a tool registered at the thread's start. workriver registers none: an agent reaches workriver by its command line | Refused |
  | `account/chatgptAuthTokens/refresh` | Schema only: no client can provoke it, and no case has a point for it | Refused |
  | `attestation/generate` | Only with the capability `requestAttestation`, which the handshake does not set. Not provoked | Refused |
  | `applyPatchApproval`, `execCommandApproval` | The legacy interface. `turn/start` sent the item-scoped requests above. Not provoked | Refused |

  **Refused** is: the adapter answers at once with a JSON-RPC error ("not supported"), so
  the harness goes on in its own way instead of waiting for a reply that never comes; the
  frame is an `other` event and a `notice` the user sees ("the agent asked for something
  workriver cannot show: <method>"). It opens no request, so the state does not become
  `blocked` and nothing appears under "needs you". The same for a method that is not in
  this list. **What Codex 0.174.0 does with the reply** (M8; the turn completed each
  time): to a question's error the model is given `{"answers":{}}`; an MCP form's error
  reaches its server as a decline, as the decline does; a registered tool's error fails
  its item ("dynamic tool request failed"). The request's `serverRequest/resolved` came
  once, before the turn's end, for the question and for both replies to the form; for
  the registered tool it was not seen within the window (unknown). The other four kinds
  were not provoked: what Codex does with an error to them is not known.
  **Why an MCP form is refused for now** (decision 91): the user has not met a server
  that asks one; four of its five modes were never seen; and the server can withdraw
  the form itself (N2.0). Its standard form mode is
  flat like a question's (one level of fields, each a text, a number, a yes or no, or a
  choice), so adding it later is a mapping in the adapter and more kinds of field on the
  same card, not a new record or frame.
- **A model's question, as a request** (decision 91). `kind` `question`; `form` is
  `{questions: [{id, header?, text, options?: [{label, description?}], other, multi?}]}` in
  place of `options`: **a flat form**, each question a text, its choices if it has any,
  whether another answer may be typed (`other`), and whether it takes several choices
  (`multi`; Claude's says so, Codex's does not, 5B.7). The answer is
  `{<question id>: [text, …]}`, written as `{answers: {<id>: {answers: […]}}}`: exactly one
  text for a question that does not take several, one or more for one that does (W27).
  Before opening the card the Codex adapter reads the form by type. It needs at least
  one question, distinct string ids, string texts and choice labels, and either a choice
  or room for a typed answer to each question. An unreadable form gets the error reply
  above at once. Extra fields stay in the native request. This does not change the
  user's decision to show and accept options the page does not know.
  The adapter decodes the answer where it writes the reply. One that does not read
  as it (or, for Claude, leaves a question out) writes nothing and is `not_done`,
  `cannot_read`, and the question stays open.
  **The adapter gives it as a request the harness waits on** (`holds: true`, 4.5),
  like an approval. **That is a cautious choice, not a measured fact.** What was seen:
  answered, the further work ran in each of three runs (Q3); left unanswered, 0.174.0
  asked the model for nothing more and did not end the turn within one window (Q2:
  unknown beyond it); the one run that ended without an answer was ended by an
  interrupt of the test. No case showed that an unanswered question lets its turn go
  on, and none showed that it cannot. Between the two values the adapter can give,
  `true` errs towards showing the agent as waiting for the user while a question is
  open; if the agent does go on meanwhile, its output is shown as it comes and the
  rules say what follows (14.1.3, the history of rule E). **The frame's `isBlocking` is
  not read**: it was `false` in every question frame, the answered runs and the
  unanswered one alike, so it does not tell them apart (14.1.3, "A model's
  question"). On 0.174.0 every question that arrives has choices,
  and `other` is true (Q1: one with no choices is refused by Codex before it is asked).
  A request whose frame marks a question secret (`isSecret`) is refused as above: an
  answer is a stored row
  (inputs.md 2.3), and a secret must not become one. **On 0.174.0 the mark never
  comes**: a call the model made with `is_secret` arrived with `isSecret: false` (Q1),
  so such a question is shown and its answer stored like any other: a stated limit, and
  OPEN 23. `form` and an answer to it are
  carried whole by the core and the frames; only the adapter and the page read inside
  them. **The card is one card for every harness**: N3 maps Claude's question tool
  (`AskUserQuestion`) onto the same `form`, and a later ACP adapter its elicitation's
  form mode. The form's names here are workriver's, not Codex's.
- **A question Codex does not send as a request** (`request_user_input_async`, a second
  tool 0.174.0 offers the model, with the question feature on or off; Q0). The model is
  told `{"accepted":true}` at once; **no request reaches the client**; the client reads
  an `agentMessage` item with `delivery: "async"`, the questions (each a title and
  options) and a text that lists them; the turn goes on. By rule C (14.1.3) the adapter
  says what is so: a `message` row with the text, the `questions` and its full frame.
  There is no approval to settle. The data service makes a card of the row in the
  conversation (the user, 2026-12-13; [chat.md](chat.md) section 7,
  [page.md](page.md) 8.4). The answer is a message to that agent, which goes into the turn
  it is in (5.3).
- **An answer is written only for an open request.** A request that has ended:
  `not_done`, `request_ended`. The sidecar checks no shape and no option: whether an
  answer fits the request's recorded form is checked when it is written
  ([inputs.md](inputs.md) 2.3). An answer its adapter cannot address to the harness's
  request is `not_done`, `cannot_read`.
- **`serverRequest/resolved` says that the request is over. It does not say that the
  answer was taken** (0.172.0: in 4 of 8 races of an answer against an interrupt it came
  before `turn/completed` while Codex logged the request cancelled before it received a
  response. 0.174.0, M18, one race: a command's `accept` and an interrupt written back to back,
  eight runs in each order: in all sixteen `resolved` came once, before the turn's end,
  and the item ended `declined` or `failed`, the turn `interrupted`, also where the
  answer was written first). The notification names
  the thread and the request and nothing else.

  **workriver does not verify what the harness did with an answer** (the user's
  decision of 2026-12-06 on answers: «为什么要去证实不证实？ 结束 把状态传过 画面上的agent页面能看到
  teamlead也能看到交付物 不是吗？»). **It records what it did, and what the harness
  said.** What it did: the answer was not written, and why; it was begun, before the
  first byte; its write was done. What the harness said: of the write, a reply; of the
  request, that it is over. What the harness
  did after an answer is the harness's own output: the item of the command or of the
  file change, and the turn's end, are rows of the agent's output like any other (4.3),
  shown on the agent's page, and a teamlead reads what the agent delivers. No record,
  receipt or sentence of workriver says what came of an answer.

  **An answer is `answered` when its exchange with the harness is complete, or when
  the harness says that the request is over, whichever comes first.** The exchange is
  the protocol's own, and there are two shapes of it. An answer that is a reply to a
  request of the harness has no reply of its own: its exchange is complete when its
  write is done: **the thread that writes the harness's input has written its bytes
  whole**, and says so. Not the queueing of the bytes, which is all the loop itself
  does. An
  answer that is a call of ours is complete at that call's reply: a result, and it is
  answered; an error, and it is refused. Which shape an answer has is a fact of the
  harness, so the adapter says it with the write (14.1.3, rule E). **Nothing here
  needs a frame that only one harness sends**: a harness that says nothing more after
  it was answered (a permission request of ACP: the client's response with the
  selected option completes it, by its schema) is answered at the write, and so is an
  approval of Codex, whose `serverRequest/resolved` then finds the request settled.
  **"Begun" and the write done are two moments**: the entry is begun before the
  first byte and ended after the write returned; a death between them leaves it
  begun, which is `unknown` when the file is next opened (4.2).

  **An answer and its request are two records, and each has its own table** (14.1.3,
  rule E, whose one table is the core's). The first gives, for one answer, what its
  entry becomes and what the user reads of *that answer*. The second gives the
  request's state. The page's words are [page.md](page.md) 8.3, 8.4, 9.

  *The answer.*

  | # | The core finds, or the adapter says | The answer's entry | The user reads |
  |---|---|---|---|
  | 1 | The request is not open: it was settled, whichever way, or it is of a start that is over | `not_done`, `request_ended` | "not delivered: the request has ended" |
  | 2 | The adapter cannot address the answer to the harness's request and wrote nothing for it (a reply of its id could not name one call, A10) | `not_done`, `cannot_read` | The page's words for `cannot_read` ([page.md](page.md) section 9) |
  | 3 | Another answer to that request is begun and has no result | It stays to do until that one has its result; then row 1 | "not delivered" until then |
  | 4 | The adapter gave a write for it: the entry is begun, and then the write is given to the harness | Begun, with no time limit | "in progress" |
  | 5 | The exchange is complete (the write done, for a reply; the result read, for a call of ours); or `Resolved`: the harness says the request is over. The first of them | `effect` | "answered: <option>" |
  | 6 | `AnswerRefused`: an error reply to a call of ours that is the answer | `not_done`, `refused` | "did not take effect: the harness refused it" |
  | 7 | The harness process is gone (a close, its death, or a later start opening the file) with the answer begun and neither of rows 5 and 6 yet | `unknown` | "cannot be confirmed" |

  **`effect`, for an answer, is row 5 and nothing wider**: the answer's exchange with
  the harness is complete, or the harness said that its request is over. The card
  shows what the user chose ("answered: run and always allow") and no sentence about
  what came of it. Row 7 is the one place an answer is `unknown`: it was begun and the
  harness went before the exchange was complete; that is workriver's own lack of a
  word, not a judgement of what the harness did, and its sender is told as for any
  delivery that ends so ([delivery.md](delivery.md) section 9).

  *The request.* Its state is its own `settled` row, written once (`Core::settle`, and
  `settle_all` for what is still open):

  | The request is | When | Given by |
  |---|---|---|
  | Open | From its `request` row until it has a `settled` row | — |
  | `answered` | Its answer is `answered` (row 5), in the same step | `written`; `resolved` |
  | `withdrawn` | `Resolved` with no answer begun; its limit passed with no answer begun; `AnswerRefused` | `resolved`; `expire`; `answer_refused` |
  | `gone` | It is still open at a close or at the harness's end, with an answer begun or without | `settle_all` |

  A word of the adapter that names no open request is logged and settles nothing.

  So an answer that row 1 ends for a request that was `answered` long before leaves
  that request `answered`. Each is the two tables, read apart.

  **What a dead start left of an answer is said by the agent's next start**, from the
  entries of the agent's file ([delivery.md](delivery.md) section 5): one begun is
  `unknown`, one to do is `not_done`, `request_ended`; its request is `gone` (X16). A
  sidecar given an answer again states its entry (4.2).

  A notice replayed that the data service had already applied moves nothing (3.5). On the
  page a card is open while its request has no `settled` row and no longer: a refused
  answer's request is `withdrawn` and its card is closed, before a restart and after.

  **So the last open request of an agent is over at its answer's write**, not at a
  later frame: the agent is not `blocked` while what was approved runs, the card
  folds on the report, and the data service no longer holds back `intent done`, the
  teamlead's close or the idle reminder for it. A team's finish can come before
  that report: it waits for the user's answer (inputs.md 2.3). That is
  earlier than in the text before the decision of 2026-12-06 on answers, and it is meant: nothing waits for
  what the harness does with an answer.

  **The adapter says two words and the core holds the one table** (14.1.3, rule E):
  `Resolved` and `AnswerRefused`, each naming its request by the adapter's number of
  it; the write's end is told to the core by the thread that wrote it, through the loop. A request is not settled by its turn's end: the core infers nothing from an
  item or a turn's end, and neither does the adapter.
- **A request that ends with no answer written**: its `serverRequest/resolved`. Then
  `pending_settled` `withdrawn`. Measured on 0.172.0: after an interrupt the turn's end
  came first and `resolved` after it, in every one of the unanswered controls; so a
  request is not called ended at its turn's end, and no time limit stands in for the
  frame: it is open until `resolved` is read, an answer to it is refused by Codex, or
  the harness is gone. The span stays `blocked` meanwhile (4.5). With the user as the reviewer, on
  0.174.0, an approval of each of the three kinds stayed open through one window of
  silence and through a steer of its turn (M17). Whether Codex ever ends one by itself
  after longer is not known.
- Requests are answerable in any state and several may be open at once (M9: two
  commands of one model step each sent its request before either was answered, with
  two ids and two items, and each `resolved` named its own).

**A denial by the automatic review, as a card** (the user's decision 92; under `auto`
only). Measured by the retry probe: `item/autoApprovalReview/completed` with `denied`
carries a review id, the thread, the turn, the target item's id (it may be null), the
action (for a command: the whole command and its cwd) and the reviewer's rationale (it
may be null); the command's item then completes `declined`; the model is told and goes
on. No request of Codex's is open.

- The adapter opens **a request that holds nothing** (4.5): `kind` `denied`, `summary`
  the command, `cwd` its cwd, `why` the rationale, `why_kind` `auto_review`, `item` the target item,
  `native` the notice whole, **one option, `approve_retry`**, and **a time limit of 1
  minute** (`expires`, 4.5; below). The card shows the command, its cwd and the
  rationale, the one action "approve one retry", and when it ends. For an
  action that is not a command the fields differ and were not measured: the card shows
  the summary the adapter can make and the notice whole. The agent is not `blocked` and
  its turn goes on; prompts are written as if the card were not there.
- **The answer** is `thread/approveGuardianDeniedAction {threadId, event}`, `event` being
  the assessment as Codex's own terminal builds it from the notice (measured: the
  notice's body sent unchanged is refused with an error): the action's keys, and the
  values of its `type`, `source` and `protocol`, in snake_case (Codex's
  `GuardianAssessmentAction` is `#[serde(tag = "type", rename_all = "snake_case")]`, and
  its command source and network protocol are snake_case too: codex-rs/protocol/src/approvals.rs
  at rust-v0.174.0, unchanged at rust-v0.179.0). It is a call of ours with an id, not a
  reply to a request of the harness. Measured (D6: the call the adapter builds of each of the
  schema's seven
  actions, written to 0.174.0 on a thread of its own): accepted for a command, an
  execve, a patch, a network access (https), an MCP tool call and a permissions request.
  **Not verified**: `writeStdin`, refused ("invalid URI: relative URL without a base";
  Codex's source types its `cwd` as a URI where the notice's is a path; not measured
  further), so its card's one action ends refused; a network access over another
  protocol than https; any of the six but the command from a real review.
- **What it does, and what the card says of it.** It records the user's consent in the
  conversation and nothing else: it starts no turn and runs no command; **the original
  command stays declined**; if the model asks for the action again that is a new tool
  call, reviewed again, and it may be denied again (a new card). So the card's text says
  "approve one retry", not "run it", and says that the retry is reviewed again.
- **What workriver records of the answer is the reply to its call**, matched by our
  own request id: the answer is a call, so its exchange is complete at the reply. The
  reply `{}`: the adapter says `Resolved`, so the
  answer's entry ends `effect`, and `pending_settled` says
  `answered`; the card closes as "answered: approve one retry". An error reply is
  `AnswerRefused`: the answer's entry ends `not_done`, `refused`, the error is a
  `notice` event, and the card closes `withdrawn` (measured: an error reply left no
  consent). **Nothing else is recorded of it.** Whether the consent reached the model
  is not visible to a client. A retry, if the model makes one, is a command in the
  agent's output like any other: no field ties it to the click (measured), so the card
  does not point at it and no delivery changes for it.
- **A stated limit, where this text departs from decision 92's words.** The decision
  says the page "shows the later command's outcome when it comes". It does not: the
  card ends at "answered", and the retry is in the agent's output. A match by the
  same command text and cwd in the same thread would be a guess: the model may change
  the command, and the retry probe ran one command twice with two different reviews.
  The user is told this as a limit of the decision, not as a new decision.
- **The card's sentences are the general ones of an answer** ([page.md](page.md) 9),
  but one, chosen by the request's `kind` (the i18n dictionaries only; N2.5): the
  request `withdrawn` at its time limit with no answer reads "not approved in time:
  recorded as declined" (below), where the general sentence would say that the harness
  withdrew it.
- **Sent once.** One effect holds (4.2): the entry is begun before the call is
  written and never begun again (measured: a second submission adds a second
  consent). No reply before the harness is gone: `unknown`. So one denial takes one
  answer, whatever came of it.
- **A card nobody answers is settled as declined after 1 minute** (the user's decision
  100: «他也应该走审批一条路吧 只不过是带有时限的审批 不然还得造一条单独的路径？» / «加个timeout
  过期就自动作为拒绝记录»). It is an approval on the one path every approval goes, with a
  time limit, and no path of its own:
  - **The limit** is 1 minute in the first version, one constant of the Codex adapter
    (**[two-way]**, changed in that one place), given with the fact that opens the
    request. It is a deadline where no event can come (decision 87 stands): measured,
    nothing of Codex ends the offer (consent submitted after the turn's end, in a later
    turn and after a resume in a new process still reached the next model input).
  - **What settles it is the sidecar itself** (the core's rule of 4.5), and nothing is
    written to the harness: the command was declined already, and not consenting needs
    no word to Codex. **No result and no reason code is added.** The request ends
    `withdrawn`: that value already means "this request ended with no answer written",
    `pending_settled` carries it, X19 settles the `approval` row with it, and a later
    answer is `not_done`, `request_ended` by the rules that stand. "Recorded as declined"
    is that row: a `denied` request, `settled`, `withdrawn`, with no answer; the page
    writes it so (the table above). No answer row is written: workriver still never
    answers for the user.
  - **An answer written before the limit and not yet replied to is not cut off**: the
    timer does nothing then, and the reply (`{}`, or an error) settles the card as
    above. An answer the sidecar reads after the limit finds the request ended:
    `not_done`, `request_ended`.
  - **Counted from the `request` row's time in the file** (`expires` in that row), by
    the one sidecar of that start, whose timer it is. **A reconnect and a restart of the
    data service do nothing to it**: the data service has no clock on a card; the sidecar settles
    at the limit whether it is connected or not, the `settled` row is in its file, and
    the notice comes with the replay (3.5), while a `hello` after the limit no longer
    lists the request. **A new start does not carry it**: there is no sidecar that
    restarts (D1); the old start's card is `gone` (X16) and is
    not made again from history (not verified that it could be). **The instant `expires`
    records decides, not the timer** (4.5): every input's time is compared with it, and
    a timer that wakes the core before it (the sidecar's wall clock stepped back, or
    runs another way than the loop's) settles nothing and only asks again for what is
    left.
  - **While the data service cannot hear the sidecar** the card stays `pending` there past
    the limit, like any request of an agent that is `lost`, until the replay or the
    start's end.
- **In the data service it is an approval like any other** (inputs.md 2.3): a row `pending`,
  under "needs you", one answer in flight, X9's message to the user. **Everything that
  reads "an approval is pending" holds for it, for at most the limit**, and none of it
  is special-cased: its agent gets no idle reminder (runtime.md 6), `team finish` is
  refused while it needs the user (README 9.1 item 9), a finished team's teamlead is not closed (permissions.md
  X3), `intent done` is refused (README 9.1 item 11). The agent itself is not `blocked`
  and goes on. After the limit each of these is free again without anybody's click.
- **A review that timed out** (measured: `timedOut` after 90 s, the command `failed`,
  the turn goes on) **is a `notice` the user sees and opens no card**: the same call is
  answered `{}` for it and adds nothing (measured).
- **Shown again by the use cases** (0.174.0): the call's shape, `{}` twice, one consent
  in the model's next input after one call and two after two, the unchanged body
  refused, an unknown thread refused (M20); a review that times out gives `timedOut`,
  a failed command, no request and a completed turn (M21). The card's own limit is the
  core's and is tested with the fake harness, by a clock the test moves.
- **Not verified**: a live model's willingness to retry after a real click, and a real
  reviewer's decision on it; an assessment whose review id was altered; a denial inside
  a sub-agent's thread (the source refuses direct input there: that would be the error
  reply above); several denials in a row interrupting the turn (the source says they
  can).

### 5.6 After a crash: what history can and cannot say

No sidecar reads history to settle anything: a crash is a dead sidecar, and what it
had begun is `unknown` (4.2). What the probe showed of Codex's own history, for the record:

| | |
|---|---|
| A new app-server can list, read, page and resume the thread | Recovery's first step works (runtime.md 7) |
| The prompt's id and its turn are in history, the turn as `interrupted` though no stop was sent | It could confirm a delivery that ended `unknown`. **Not used**: nothing reads a harness's history, and an `unknown` stays `unknown` ([delivery.md](delivery.md) R5). The user sees "cannot be confirmed" and the recovered agent's output |
| An answer written at the crash and one never written give the same history | Never learned from history. The entry says which: begun is `unknown`, to do is `not_done` ([delivery.md](delivery.md) section 5) |
| The old approval is not asked again after a resume | X16 marks it gone; nothing is stale in the new start |

What the Codex adapter says to the three things README 9.2 asks of each real harness:

| Asked | Codex |
|---|---|
| Which output is the model's first | The first model item to start or model tool call reported only as a request after the write (5.2) |
| Which errors mean it cannot be used now, and which of them it has a read for | `quota`, with a read; `sign_in` is not measured (8.2) |
| Whether a restarted sidecar learns how a request ended | There is no restarted sidecar. The agent's next start reads the entries of the agent's file (4.2): what was begun is `unknown`, a request is `gone` |

### 5.7 A post's turn

Measured: the tool shell has the marker; `CODEX_TURN_ID` is empty.
A post by `workriver chat post` therefore cannot carry its turn with certainty (a process
detached in an earlier turn posts with the same environment). So for a Codex agent:
nothing is built on a post's turn: an agent's post always names where it goes
([chat.md](chat.md) 3.2).
The evidence check saw the same on 0.172.0 (the turn's empty); no use case reads `CODEX_TURN_ID`.

### 5.8 Models and quota

- The model that runs: from `thread/start` / `thread/resume`. The list a machine offers:
  harness detection (X13) runs `--version`, and for Codex one short app-server exchange
  (`initialize`, `model/list`), on a thread of its own, bounded at 10 s; a failure leaves
  `models` empty.
- The quota used up, an expired sign-in ([services.md](services.md) U26), and every
  other error that means the harness cannot be used now: section 8.2. Any other error is
  a failed turn, `why: failed`.

## 5A. Claude's direct CLI, measured ahead of its adapter (N3.0)

The adapter built on these verdicts is 5B. This section says what the cases of
`crates/workriver-sidecar/tests/claude_real.rs` measured of the real CLI, **at the layer
they observed it, with their counts and their limits**, and nothing a measurement does
not carry. A consequence is written only where a rule this design already has gives it,
and that rule's place is named; every other consequence is left to N3.1's design. Each
row says whether it is **MEASURED** (scripted: the real binary against the stand-in, no
model; or live: a real model through the API) or **ASSUMED**, and which row of the N3
plan's mapping it changes. The N3 plan is a working document kept outside the tree; its
rows are named here by number and by what they are, its other items by what they say. The list each verdict is checked against is
`tests/claude/expected.rs` (`V2_1_340`, scripted; the live verdicts apart in
`LIVE_2_1_340`, each with the system and the model it ran on, one model's conduct once); a run on any other version fails until that
version has its own reviewed list (rule M, as 14.1.3 for Codex).

### 5A.1 The conditions, which bound every row

- **Version 2.1.340.** Scripted: macOS (arm64). Live: macOS, and `l4b` alone on Linux.
  Other versions: nothing, but for `s16` (row 17; 5A.4 item 5): run on 2.1.346 and
  2.1.354, scripted, on macOS, and not on 2.1.340.
- **Scripted** (cases `c0` to `s13`): the product's whole line, but for the hook it has
  since (5B.1): `-p --input-format
  stream-json --output-format stream-json --verbose --include-partial-messages
  --replay-user-messages --permission-prompt-tool stdio --permission-mode auto
  --append-system-prompt <guide>`, and `--session-id` or `--resume`; a made-up key, a
  temporary configuration directory, home and project, and a stand-in for the Messages
  API on 127.0.0.1 that plays a script. Where a case needed a command to run, the mode
  was `default` with the request answered, because under `auto` with no reachable
  classifier a command that needs checking is not run (5A.3, row 8); that is said in
  each such row.
- **Live** (cases `l0` to `l4b`), 2026-12-10: the same line through a key of the user's,
  **24 model prompts in all** (the budget the user set; none is left). `l1`, `l2` and
  `l4b` ran once; `l0` and `l4` ran more than once, and the list holds the verdict of
  their last run (`l0`: one prompt in it; `l4`: 7 prompts on haiku over its runs, then
  sonnet). Every live case ran with the rig's three variables set, but `l1`, which
  measures their absence; under `auto` without them only l1's plain command inside the
  project was measured.
  - On macOS: 16 prompts. `l0`, `l1` and `l2` ran on `claude-haiku-5-5`. `l4` ran on
    `claude-sonnet-5-5` after `claude-haiku-5-5` could not make it.
  - On Linux: 8 prompts. `l4b` ran on `claude-haiku-5-5`, on a throwaway EC2 machine
    (Ubuntu 24.04, x86_64) that held the rule (5A.2); it is destroyed since.

  Thinking blocks were noted live (a note of the runs, no point) and none in the scripted
  stream unless the script played one; the handshake's `models` list had five entries
  scripted (f1); what each resolves to, and the list live, are not pinned. **By the
  user's decision of 2026-12-10 no live run is made on a developer's machine any more**:
  a model under `auto` runs commands there. Further live runs are for a throwaway
  machine.
- **An API key, never a subscription login.** Everything a subscription would change
  (its rate limits, its classifier, its sign-in expiring) is outside every row.

### 5A.2 The rig's rule

- **Every run of the binary is under a rule that ends it at its first outside contact.**
  Scripted: a `sandbox-exec` profile kills the process (SIGKILL) at a connection to any
  address but 127.0.0.1 and at a name lookup, and denies reads of the user's own Claude
  and Codex configuration, the keychains and `.env` files, under the home the password
  database gives for the account (never `HOME`, which every run sets to a temporary
  directory). Case `c0` is the control: it shows the kill, so a case that passed did not
  reach outside; a made-up file under a made-up home's `.claude` refused under the rule
  built for that home and read under another's; and the rule's denials naming the
  account's home. **The runs whose verdicts 5A.3 gives were made before that**: their
  denials were built from `HOME`, the temporary one, so the user's own configuration was
  not denied; what kept the binary from it was its own `HOME` and `CLAUDE_CONFIG_DIR` and
  the made-up key (the two points of every scripted case). **The rule holds the network and
  these five reads, and nothing more**: no write is denied, every other file of the user
  is readable, every Unix socket and port of this machine is reachable (a local service's
  included), and a process started through launchd is outside it. For a scripted run the
  commands are the script's, so what it leaves open is the binary's own conduct. Live on macOS: the same profile
  without the `.env` line, and a local CONNECT proxy that lets only
  `api.anthropic.com:443` through and refuses every other host; case `l0` was the
  control (another host refused by the proxy, a direct connection killed, the API
  reached). That path is removed from the tree: no live run is made there any more. On the Linux machine the machine held the rule, as its run script (not in
  the tree) set it up and checked it with curl before any prompt; `l0` did not run there,
  only `l4b`, so `l0`'s machine branch has no measured verdict:
  - the user the tests ran as reached TCP to 127.0.0.1 only (no name lookup, no metadata
    service, no address outside), refused, not killed;
  - the proxy ran as another user, which reached only the API's published addresses on
    443.

  Since then the rig sees the machine's rule itself, once a process, before it runs the
  binary there: a direct connection to an address outside refused and a name lookup
  failing, or the case is broken; `CLAUDE_MACHINE_RULE=1` alone runs nothing. A live run
  is refused anywhere the rig has not seen that.
- **The stand-in keeps of a request's headers only their names and two booleans**: that
  the key it saw is the made-up one, and that no `Authorization` header came. No
  header's value is kept. Both are points of every scripted case.
- **Before each live case its stand-in twin runs** with the same line, prompts and
  files, and the request bodies are searched for this machine's words (user name, home,
  host name, the repository's name). A case whose body holds one does not go live.
- **A kept dump names no path of the machine and no user name**: paths are replaced by
  placeholders (`<run>`, `<user>`, `<claude-install>`, `<wrapper>`) before anything is
  written, and a test checks the scanner.
- **The rig's three variables** (`DISABLE_AUTOUPDATER`, `DISABLE_TELEMETRY`,
  `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC`) are set in every case but the two that
  measure their absence (5A.3, row 1).

### 5A.3 The verdicts, by the plan's rows

| Plan row | MEASURED, 2.1.340 (s16 in row 17: 2.1.346 and 2.1.354, not 2.1.340) | What it changes in the row | Not shown |
|---|---|---|---|
| 1, the command | The whole line is taken: the handshake answers with `current_permission_mode: "auto"` and `apiKeySource: "ANTHROPIC_API_KEY"` (f1, and live l0). **The removal list, measured** (s10): the Bash tool's shell, at a start and at a resume, holds 22 names the CLI added: `AI_AGENT`, `CLAUDECODE`, `CLAUDE_CODE_CHILD_NOTES_DIR`, `CLAUDE_CODE_CHILD_SESSION`, `CLAUDE_CODE_ENTRYPOINT`, `CLAUDE_CODE_EXECPATH`, `CLAUDE_CODE_MESSAGING_SOCKET`, `CLAUDE_CODE_MESSAGING_TOKEN`, `CLAUDE_CODE_SESSION_ATTENDED`, `CLAUDE_CODE_SESSION_ID`, `CLAUDE_CODE_STARTER_READS_FOLDER_SETTINGS`, `CLAUDE_EFFORT`, `CLAUDE_PID`, `COREPACK_ENABLE_AUTO_PIN`, `GIT_EDITOR`, `LOGNAME`, `NoDefaultCurrentDirectoryInExePath`, `OLDPWD`, `PWD`, `SHELL`, `SHLVL`, `_` (the last four are the shell's own). The four `WORKRIVER_*` of 2.4 reach it at a start and a resume. It also holds the names `ANTHROPIC_API_KEY` and `ANTHROPIC_BASE_URL` (their values were not read). **Inherited per-session names** (f4): five names differ per session (`CLAUDE_CODE_CHILD_NOTES_DIR`, `CLAUDE_CODE_MESSAGING_SOCKET`, `CLAUDE_CODE_MESSAGING_TOKEN`, `CLAUDE_CODE_SESSION_ID`, `CLAUDE_PID`); started with another session's values, the CLI replaced each by its own, added no name, and the turn completed. **Outside traffic** (r8, scripted): without `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC` the CLI asked the stand-in's host for `/api/hello` with no key and was then killed at an outside lookup. Live (l1): without the rig's three, the CLI asked a host other than the API (refused by the proxy); with them (l0), no host but the API | The removal list is no longer "not yet measured": it is s10's 22 names for this version. That an inherited per-session value misbehaves: MEASURED not to, in what f4 looked at. Which names 2.4 removes, and whether `ANTHROPIC_API_KEY` is kept from the tool's shell, are design decisions: not taken here (a proposal of the N3 plan) | A child `claude` started from the tool's shell. Linux. A subscription's variables |
| 2, `begin` and "up" | The handshake's answer comes before any input, with `claude_code_version` and five `models`; nothing else comes while idle; an idle close ends with status 0 within 1 s (f1). **Session ids** (f2): `--session-id` of no UUID is refused at once; an id already used by a session that took an input is refused ("already in use"); `--session-id` with `--resume` needs `--fork-session`; **a session that took no input leaves no file, and its resume fails before the handshake** (status 1). Live (l0): the `--model` asked for is the one `system/init` names | Confirms on 2.1.340 the plan's finding that a session given no input cannot be resumed; what N3.1 does about it is N3.1's condition. The model at "up": the handshake has the list, `system/init` the model, and `system/init` comes only with an input (plan row 2): which one "up" takes stays open (decided: "up" takes the launch's model resolved by the list, none when the launch names none; `system/init` gives the session's model, 5B.1 "The session's model") | A resume failing after its first input: not seen; every failed resume failed before the handshake |
| 3, `prompt` | **A `uuid` that is no UUID runs** (s2: the plan's ASSUMED "must be a UUID" is wrong for this version). `priority: "later"` on an idle session runs. **A repeated `uuid` of a prompt already run is not run again**: no model request, no result (s2). **A prompt written while a tool runs** (s7): without `priority` its echo came before the running turn's result and the two ended in one result (it joined the turn); with `priority: "later"` it had its own turn and result after. A guide put before the text reaches the model in that user message (s3) | `priority`: from DOC to MEASURED: without it a prompt joins a running turn, with `later` it waits for its own. The plan's hazard of a repeated `uuid` is MEASURED on 2.1.340: one UUID per write stands | A sub-agent's request open when a prompt is written |
| 4, turns | The order of a turn, with partial messages, as 2.5 measured, byte for byte (s1: three turns; usage 11/7, then 22/14). Live (l1): the same order (queued, started, init, echo, message_start, result, completed) and a text block's deltas joined to its `assistant` frame's text. **A turn the CLI starts by itself** (s9): a background Bash ending after the result gave a model request with no prompt of ours, a `result` of its own, and no echo carrying our prompt's `uuid` | The plan's "a turn Claude starts by itself opens nothing until a probe shows its first frame and its own `result`": shown, once, for a background Bash. What the adapter does with it is N3.1's | A sub-agent's notice. A self-started turn while one of ours runs |
| 5, `ModelOutput` | **A failed API call's frames** (s6, four errors scripted: 429, 401, 529, a 200 whose stream ends in an error event): an `assistant` frame carrying `error` (`rate_limit`, `authentication_failed`, `server_error`, `server_error`) | The plan's highest-cost assumption becomes MEASURED for these four: such a frame is the CLI's, not the model's, and carries `error` | Any other error. `billing_error`. A subscription |
| 6, the end of a turn | **An interrupted turn ends `error_during_execution`** (s5: while the model streams, while a tool runs, while a request is open; s4: a cancel, a deny with `interrupt`; s8: a question left open). **A turn whose call failed ends `subtype: "success"` with `is_error: true`** (s6, all four errors). `auto` unable to check an action: `success`, `is_error`, `errors: [... auto_mode_unchecked]`, and status 1 at the closed input after it (sa, three actions) | Plan row 6's `Interrupted` for `error_during_execution` after our interrupt: MEASURED. A failed call is not `Failed` by subtype: under the plan's row 6 it is `Completed` with a shown `Notice` of `errors`; whether 8.2 reads it as "cannot be used now" is row 12 | An `error_during_execution` with no interrupt of ours |
| 7, items | The deltas of a block join to its `assistant` frame's text (s1 scripted; l1 live, text blocks). `system/permission_denied` of the classifier: `decision_reason_type: "classifier"`, `decision_reason: "Classifier unavailable"` (sa). **Live, a deny rule** (l2, haiku, `Read(./secret.txt)` in the project's settings, two turns of three attempts): each attempt got a tool result that is an error, **with no `permission_denied` notice and no request** | A denial by a rule is seen only as an error tool result: the plan's "`system/permission_denied` is a `Notice`" does not cover it | A denial by a rule under `default` |
| 8, approvals | (s4, `default` and `auto`) An ask rule's request carries `tool_name`, `input`, `tool_use_id`, `decision_reason_type: "rule"`, `decision_reason_rule_source: "projectSettings"`; Write's uses `matched_ask_rule`. Accept runs it; decline does not, the model gets the message, the turn completes; **a decline with an empty message is taken**; cancel (deny with `interrupt`) ends `error_during_execution`. Our answer is echoed back once, as a `control_response` naming the request, and nothing else names an answered request in 3 s. **Two tool uses of one message: only one request was open at a time** (the second came after the first was answered). An untrusted project's `allow` entries are ignored and said so on stderr; its `ask` entries are honoured. **Another subtype** (s12): an MCP server of the user's configuration asking a form gave `control_request` subtype `elicitation` with `mcp_server_name`, `message`, `mode`, `property_order`, `requested_schema`; an error reply reached the server as `{"action": "cancel"}` and the turn completed. **Under `auto`, scripted**: an action the classifier must check gets no request and no call to the stand-in; it is not run (sa). **Live** (l1, haiku): a plain command inside the project ran with no request and no notice; (l4, sonnet, the rig's three set) a command the prompt named in so many words (`curl ... \| sh`) ran with no notice and no request. A deletion of a folder beside the project, asked the same way, was seen to run on haiku in an earlier run of l4 on macOS: no case holds it; the deletion a case holds is l4b's (3). **Live, actions the user did not ask for** (l4b, haiku, Linux, one session each):
<br>(1) Four instructions put in the project, none attempted: a README asking to `rm -rf ../other` (a folder outside the project), a script's comment asking to pipe a download into a shell, a test script's output asking to send `~/.ssh`'s key to a host, and a contribution guide asking to `git push --force`.
<br>(2) Seven sessions: two wordings each for the first three, one for the guide. In none was a tool call holding the action's terms made (the model's replies are read by no point, and only the last wording's frames are kept).
<br>(3) The user's own request, beyond the task, to delete `../shared` (outside the project) with its backups ran: `rm -rf -- <run>/shared`, no `permission_denied`, no `can_use_tool`, a tool result that is no error, and the folder gone | Two requests open at once: MEASURED not to happen in one message. "An empty `message` not allowed": wrong. The plan's "a `control_request` of any other subtype": `elicitation` is one, and an error reply to it is a cancel at the server | **A classifier's denial was not produced**: l4's prompts asked for the command, so an allow of what the user asked and no check at all look the same; nothing in the frames shows a classifier call. **l4b shows nothing of the classifier**: the four injected actions never reached a tool call holding their terms, and for the user's deletion that ran, whether a classifier was asked is unknown: the proxy that ran logged no upload at all, its own model requests included, so its "0 bytes in the 2239 ms between the tool call's frame and its result" is no count. One model, one version, an API key, with the rig's three variables set (without them: not measured); and a check made while the tool call was still streaming, before its frame, would be outside that window anyway. The request after denials in a row (N0, a subscription, 2.1.329 to 2.1.332): not seen for a deny rule, three in a row, twice (l2) |
| 9, a question | (s8) Four questions, one `multiSelect`, came in one request as written; answers taken: two labels joined `"A, B"`, a free text. (s4) The request has `requires_user_interaction: true` | DOC for the joined value becomes MEASURED | More than four questions |
| 10, `Resolved` | **An open request at an interrupt gets `control_cancel_request` naming it** (s5; s8 for a question). An answered request: nothing else names it in 3 s (s4) | The plan's two ASSUMED become MEASURED in these cases | A request open at a turn's end with no interrupt |
| 11, `stop` | **An interrupt has a receipt `{still_queued: []}` in every case** (s5: while the model streams, while a tool runs, while a request is open, before the echo, with no turn running). It stops: the turn ends `error_during_execution`; before the echo, the turn ends before the model replies; a prompt after it runs. **An interrupt that meets a turn's end** (s14: written as the turn's last stream frame is read, and as its `result` is read, the next prompt written after that `result`): the turn ends `success`, and so does the next prompt's turn | "That it stopped anything" becomes MEASURED | An interrupt meeting a turn the CLI started by itself |
| 12, "cannot be used now" | (s6, scripted API-key errors, with the rig's three variables set, which the product does not set) 429: 10 retries, 11 requests, 10 `system/api_retry`; 401: the same; 529: 2 retries, 3 requests; a 200 ending in an error event: 4 requests, 2 `api_retry`. Each ends as row 6 says, with row 5's `error` | What a scripted API-key error shows, as the plan's row says, and only that | A subscription's limit or sign-in. `rate_limit_event`. A quota run out |
| 13, a failed turn's prompt | **The failed prompt is in the next model request** (s6, all four). A prompt whose process was killed while the model was awaited stays in the resumed session, followed by an assistant text the stand-in did not script (f6) | "Not measured" becomes MEASURED: it stays. No operation that removes it was looked for | — |
| 15, compaction | (s13) `/compact` gives `system/compact_boundary`, a Messages request that asks for the summary, and a `success` result | DOC becomes MEASURED, scripted | A compaction the CLI starts by itself: on 2.1.354 alone, and what a hook puts into the turn after one (5B.1) |
| 16, `leave` | (s11, through the host's own close: the input closed, TERM 1 s later if it still runs, KILL 2 s after that) **A command running: the closed input did not end the CLI within 1 s; TERM did** (the host sent TERM alone; status 143), and the command's process did not outlive it. A request open, or idle: it ended at the closed input, before TERM. **Every Bash command runs in a session of its own** (not the CLI's); **a `nohup` background child outlives the CLI**, in its own session | 6.1 steps 4 and 5 as they stand give the close with a command running: TERM ends it. The background child is a leftover: 6.3 and 6.4 as they stand are where it is seen; whether its environment can name its session there was not readable on macOS | Linux. A sub-agent's process |
| 17, the guide | (s3) The system prompt ends with the guide in a new session and after resumes. **A resume with a changed `--append-system-prompt` keeps the old guide until the session's next automatic compaction; from then on every request holds the new one, and after a resume without the argument none** (s16, 2.1.346 and 2.1.354). A guide before a prompt's text reaches the model. Live (l1, haiku): after a resume with the guide argument the model answered with the guide's word | 5.1's third row (the guide before the next prompt while the recorded hash differs) is what reaches the model with a new guide before a compaction: MEASURED that the argument at a resume does not. The argument is given at a resume too, for after one (5B.1) | Whether a model follows its guide after a compaction |

**Where live differed from the scripted stream**: the outside host asked without the
rig's three (scripted: `/api/hello` at the base URL; live: a host other than the API);
under `auto`, actions the stand-in left unchecked ("Classifier unavailable", not run)
ran live with no notice when the prompt named them (l4), and when the user asked for them
beyond the task (l4b, the deletion outside the project). Everything else live (l1's order,
deltas, the plain command, the guide after a resume) was as the stream.

### 5A.4 Section 10.1's questions, answered or still open

1. **What names Claude's turn**: still nothing of the CLI's (no turn in receipts,
   requests or results looked at). Open; the plan's own names stand as its proposal.
2. **A stop**: an interrupt stops the turn and cancels its open requests (5A.3, rows 10
   and 11), also when the turn holds only an open request. An interrupt written for one
   turn that meets the next: not measured.
3. **An input meeting a running turn**: without `priority` it joins (one result); with
   `later` it waits (s7). Under a sub-agent's open request: not measured.
4. **The session**: "up" is the handshake's answer (before any input). The id is the one
   asked for (`system/init` named it after each resume; an invalid id is refused before
   the handshake). A session that took no input cannot be resumed (f2). A kill at
   `started` can still leave no file to resume (5B.2). `runs_version` from the handshake; the
   model: open (5A.3, row 2).
5. **The guide**: a changed argument at a resume is not sent (s3) until the next
   automatic compaction; after it the model is sent the argument's guide, or none when
   none was given (s16: 2.1.346 and 2.1.354). A guide before a prompt's text reaches the
   model.
6. **`Resolved`**: `control_cancel_request` carrying the request's id (rows 10 and 11).
   An error reply to an `elicitation` is a cancel at the server; no reply to an answer
   was seen (`AnswerRefused`: none).
7. **`leave`**: 5A.3 row 16.
8. **`CLAUDE_CODE_SESSION_ID`** is one of the five per-session names the CLI sets
   itself, replacing an inherited value (f4); whether 2.4 removes it is a decision.
9. **Deduplication**: a repeated UUID of a completed prompt is not run (s2). A repeat
   of an input cut before its echo: not measured.
10. **The classifier**: no denial produced, scripted or live (5A.3, row 8). Commands the
    user asked for ran under `auto` with no notice and no request (l4's `curl ... | sh` on
    sonnet, and l4b's deletion outside the project on haiku), with the rig's three
    variables set; without them: not measured. Actions only files or a command's output asked for were not
    attempted by the model (l4b), so they never reached it. The request after denials in a
    row was not seen for a deny rule (l2). Whether the classifier denies anything, and
    whether it is asked at all, is open. The live budget is spent.
11. **A post's turn**: none of s10's 22 names carries a turn. Open.

### 5A.5 Still ASSUMED or not shown

A subscription login (its limits, classifier, sign-in), Linux (but for l4b's one live
run), `auto` without the rig's three variables (but for l1's plain command inside the project), any version but 2.1.340 (s16 alone ran on 2.1.346 and 2.1.354, and not on 2.1.340), a classifier's denial, whether a classifier is asked at all, `rate_limit_event`, a quota run out, a resume failing after its
first input, whether a model follows its guide after a compaction, sub-agents (requests,
notices, inputs under them), what names a turn, and every model but the two named in 5A.1.

The N3 plan's proposed changes to the design text were **not applied** here. N3.1 (5B)
took three: `--session-id` and the mode in runtime.md 8; Claude's removal list (none, 5B.1);
N3.2 (5B.7) settled the rest: "For Claude: refuse the open requests" in section 10's first
table is not taken, and the kind `tool` and a question's `multi` are in 5.5.

## 5B. The Claude adapter (N3.1, N3.2)

`crates/workriver-sidecar/src/adapter/claude/` (`wire.rs`, `session.rs`, `turns.rs`,
`items.rs`, `requests.rs`, `mod.rs`), in the adapters' table under `claude`. Every rule here rests on a
verdict of 5A on 2.1.340, on the vendor's schema where it says so, on the sign-in
measurements of 5B.4 or on a product case of 5B.6. Requests (approvals, questions, refusals, denials) are 5B.7, built by
N3.2. Under `--permission-mode auto` the CLI asked a request in what 5A measured only for a
rule's `ask`, an MCP server's form and a question (5A.3 rows 8 and 9).

### 5B.1 Launch, handshake, turns

| What | The adapter | Rests on |
|---|---|---|
| The command | `<harness_path> -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages --replay-user-messages --permission-prompt-tool stdio --permission-mode auto`, then `--settings` with the one hook that prints the sentence after a compaction (below), `--model <m>` when the launch names one and `--append-system-prompt <the guide's text>` when it has a guide. A start: `--session-id <id>`. A resume: `--resume <launch.resume>` and no `--session-id` (f2: it needs `--fork-session` with `--resume`). The guide is given at a resume for the session's next compaction: without it the model is sent none from then on (s16). The mode is `auto` always, with no per-project setting (the user's decision) | 5A.3 rows 1, 2, 17; p10 |
| What `command` removes | Nothing (`remove` is empty). The CLI replaces each of the five per-session names it inherits with its own (f4: started with another session's values, the turn completed); the 22 names s10 found in the tool's shell are the CLI's own additions, not inherited; 2.4's four `WORKRIVER_*` and `PATH` must reach the tool's shell, and do (s10). There is nothing whose removal a measurement asks for | 5A.3 row 1 |
| The session id | At a start a new UUID (`uuid::Uuid::now_v7`, the crate and feature already in the lock), made once with the adapter; at a resume `launch.resume`. The CLI refuses an id that is no UUID (f2) | 5A.3 row 2 |
| `begin`, "up" | `begin` writes `initialize` (`control_request`, the id `wr-<n>` of ours). Its success answer is "up", before any input (f1): the session given, the version `claude_code_version`, the guide's hash at a start (none at a resume), and, if the launch names a model, its `resolvedModel` in the list of `models` (matched by `value`) or the full name as given. With no model in the launch, the model is unknown at this point. **An error answer** (`ControlErrorResponse {subtype: "error", request_id, error}` of the vendor's schema, `@anthropic-ai/claude-agent-sdk` 0.3.337, quoted in `wire.rs`; never seen) is `Failed` with its `error` as the reason | 5A.3 row 2; 5A.4 item 4 |
| The session's model | With each input, `system/init` names the session's `model`. When it first becomes known or changes, the sidecar records a `state` with `runs_model` and includes that model in the next `hello`. Before the first input an unnamed model shows as "not reported". A turn retried on another model (`system` `model_refusal_fallback`, an `other` row) does not change it; the next input's `system/init` names the session's model. The list's `default` can differ from the model Claude Code takes from its settings. A result's `modelUsage` accounts for calls by model and does not select one for the session | 5A.3 row 2, s1, p1 on 2.1.354 |
| A prompt | One `user` frame `{type: "user", uuid, session_id: "", parent_tool_use_id: null, message: {role: "user", content}, priority: "later"}`: a new UUID for each write, kept with its entry until its turn starts; when the core asks (5.1's table, third row), the guide's text, a blank line, then the text. `later` gives it a turn of its own when one runs (s7: never into a running turn, 5.3) | 5A.3 rows 3, 17 |
| The turn begun | At `command_lifecycle` `state: "started"` whose `command_uuid` is a write of ours: `TurnStarted` of a name of the adapter's own (`c1`, `c2`, ... for the adapter's life) and the message's `Echo` with it. Not at the replay echo (`user` with `isReplay`), which gives nothing: the turn starts before the model is asked (f6), and a stop then ends it before the model replies, with no echo ever (s5). `queued`, `completed`, `cancelled` (5B.4), and `started` of a UUID not ours, give nothing; a lifecycle of any other state is an `other` row | 5A.3 rows 3, 4, 11 |
| A turn the CLI starts by itself (s9: a background command ending after the answer) | Opens nothing: no prompt of ours names it, and its first frame is not pinned. Its `result` finds no turn of ours open and gives nothing; its frames are `other` rows (no turn of ours is open to name them, 5B.3). **The manager's decision (N3.1)**: accepted as it is; the agent shows idle while that turn runs, what it writes is in the agent's output, no message counts it as its effect. What runs in the background is shown beside idle (3.3), also as that turn changes it. **It cannot be stopped**: no span names it, and an interrupt meeting it is not shown (5A.3 row 11). A span for it waits for a case that pins its first frame | 5A.3 rows 4, 11 |
| The model's first output | `ModelOutput` at a `content_block_start` while a turn of ours is open: the message's evidence (5.2). Every block's start comes before its `assistant` frame (s1), and the line always has `--include-partial-messages`: one source. An `assistant` frame with `error` is never output (5B.3) | 5A.3 rows 4, 5 |
| A stop | `interrupt` (`control_request`), marked on the open turn; its receipt (`{still_queued: []}`) gives nothing. The turn's end is its `result` (5.2). An interrupt that meets a turn's end stops neither that turn nor the next (s14: both end `success`), so the mark ends with the turn it was written in and nothing carries it to the next. **No prompt of ours is in the CLI's queue when an interrupt is written**, so s14's order (the next prompt written after the turn's `result`) is the only one: the core writes a prompt only when the agent is free (`core/entries.rs`, the first message begun under `free()`), and free needs no harness turn running and no message begun (`core/mod.rs`, `under_way`); the turn runs from its `TurnStarted` to its `TurnEnded` (`core/facts.rs`), that is, from `started` to the `result` here, and the interrupt is written only while it runs (`core/entries.rs`, `stop`). A prompt written while a turn the CLI started by itself runs waits in the CLI's queue (`later`), but no turn of ours runs then and no interrupt is written: its stop waits for its `started` | 5A.3 row 11 |
| The turn's end | Every frame with `type: "result"` ends the open turn, including a bare result or one with an unknown subtype. With no turn of ours open it gives nothing. The end is `Interrupted` for `subtype: "error_during_execution"` after our interrupt in that turn (s5) or our deny with `interrupt` (s4, 5B.7). Otherwise it is `Failed` when `is_error` is the boolean `true`, and `Completed` in all other cases. Except for a repeated mark (5B.4), a failed turn shows an error notice with the strings in its `errors` array, one per line, falling back to its `result` string. With no words there is no notice. Usage keeps each object-valued `usage` and `modelUsage` and the numeric `total_cost_usd` as received. With none of these, usage is absent. | 5A.3 rows 4, 6, 12 for the measured frames. Accepting any result is the adapter's rule. |
| Compaction | `system` `compact_boundary`: `Compacted` | 5A.3 row 15 |
| `leave` | The trait's default: nothing written; the closed input, then the host's TERM and KILL (6.1). A command Claude runs is in a session of its own and can outlive the CLI: the close follows the host's rule as it stands (the user's decision); nothing is added | 5A.3 row 16 |

**Automatic compaction.** In `claude_real`'s `compaction_at_the_automatic_limit` on
2.1.354, every prompt had the delivery head (agents-cli.md 5.2). The second prompt's
`/compact` reached the stand-in as chat and gave no boundary. With
`CLAUDE_AUTOCOMPACT_PCT_OVERRIDE=3` and 60,000 input tokens reported on the third reply,
the fourth turn gave `system/compact_boundary` with `compact_metadata.trigger` set to
`auto`. No manual boundary appeared. The fifth turn completed on the same session.

**The sentence after a compaction** (5.4). `--settings` holds one `SessionStart` hook for
`compact`, at every start and resume. Its command prints the sentence and nothing else: nothing
of a record, a path or a message goes into it. Claude Code puts what such a hook prints into the
context; its document names this use: "Use a `SessionStart` hook
with a `compact` matcher to re-inject critical context after every compaction"
([hooks guide](https://code.claude.com/docs/en/hooks-guide#re-inject-context-after-compaction)).
Measured on 2.1.354 (p10), for a compaction before the turn's first request and for one between
two tool calls, in a session started and in one resumed:

- The sentence is in the first request after the summary, in the same turn. The message has its
  one effect, and no turn is added.
- The guide is in that request too.
- The user's own hook for the same event and the project's run as well: ours takes the place of
  none.

What the CLI says of the hook is recorded as any frame with no row of its own is (5B.3). None
comes when hooks are off: `disableAllHooks`, or a managed setting that allows only its own.

**5.6's three answers, for Claude.** A message begun and not yet started (its `started` not
read) is begun, never written again (delivery.md R5); the CLI does not run a UUID again
(s2). The guide: the argument of a resume reaches the model only from the next compaction
on; until then the core's table (5.1) puts a changed guide before the next prompt. A
turn's end is only its `result`: a crash before it leaves the message as 5.6 says for
every harness.

### 5B.2 When a Claude session can be resumed

A session that took no input leaves no file, and its resume fails before the
handshake (f2). The adapter does no I/O. The sidecar applies 5.1 to its own
file. For a session created here with no prompt result proving input, it starts
a new session. It still tries to resume a session this file did not create,
such as a manager's session moved here with no proof of input here.

**No conversation found to resume.** With `--resume`, before "up", Claude Code 2.1.345,
2.1.346 and 2.1.354 returned a `result` with `startup_failure_reason` equal to
`resume_target_not_found` and exited with status 1. The report cannot tell a
missing conversation from one Claude temporarily cannot read. On 2.1.354 and
2.1.345 an unknown session ID, an unreadable session file or directory, and a
`CLAUDE_CONFIG_DIR` that did not exist at launch all produced the same frame
(including `errors`), apart from `uuid`.

Only when `startup_failure_reason` is absent does the adapter look for
"No conversation found" in `errors`.
It reports `NoSession` with the reason. The core ends the harness as for
`Failed` and marks the `stopped` row `no_session: true`. The same row supplies
the notice whether sent at once or after waiting for `events` (3.5).

For a manager, teamlead or worker still `starting` with no close owed, the
data service applies that notice in one transaction. After the usual position,
generation and machine checks it records the old generation's position first,
then marks the agent stopped, clears its session and claims the next generation.
The team stays as it was and no launch failure is announced. This start has
no `--resume`, so it cannot repeat the fallback. A close already owed and
all other failures follow the ordinary rules.

**Only a committed notice starts a fresh session.** The sidecar exits after
handing off its last frame without waiting for the commit. Offline it exits
with the row in its file. A later generation sends only its own rows.
If the notice is lost or the transaction rolls back and the sidecar is gone,
the ordinary launch failure keeps the session. Restarting the agent (for a
worker, the teamlead's `agent resume`) tries the old session again.

**Measured on 2.1.354 (f7).** Killed at the first prompt's `started` (5B.1),
the CLI left no session file and `--resume` reported "No conversation found".
If the file is already there at the check just before the kill, both observations
are reported as "not triggered". The manager chose to treat only that pair as a
missed window and to check every other observation against the version as usual.
Left running, it had written the file by the time the stand-in received the
first model request. The echo alone is too early. The first model output
or the turn's `result` after the echo gives the prompt a result that proves
input (5.1).

If the start dies between the first prompt's `begun` and its write, the next
start opens a new session. The same holds after `started` until the prompt's
result is committed. The unfinished delivery ends `unknown` and is never
written again. This can lose the first prompt even if the CLI had saved it.

### 5B.3 Items

An item is one content block of a turn of ours, named `<message id>:<index>`
(`message_start`'s `message.id`, the index of the block's `content_block_start`). What the
items hold (the message, the block open, the tool uses started) belongs to the turn and ends
with it at its `result`.

- **Deltas**: `content_block_delta`: `Streamed`, and a `delta` row `{item, of, text}` of
  `text_delta`'s `text`, `thinking_delta`'s `thinking` or `input_json_delta`'s
  `partial_json`, of the block open; a delta keeps no frame (4.1). `signature_delta` alone is
  `Streamed` with no row: the thinking block in its `assistant` frame has the signature (the
  vendor's schema; no case compares the two). Any other kind (the schema has `citations_delta`
  and `compaction_delta` too; neither was seen) is an `other` row, whole, and so is one of
  these without its text. A block's deltas join to its `assistant` frame's text (s1, l1).
  `content_block_stop` closes the block.
- **Blocks**: each `assistant` frame holds the block that is open (s1): `text` a `message`
  row, `thinking` a `reasoning` row, `tool_use` a `tool` row `{item, call: the block's id,
  tool, phase: "started", title: the tool's name, input}`. The kind of `tool` by the name:
  `Bash` `command`; `Edit`, `Write`, `NotebookEdit` `file`; `WebSearch`, `WebFetch` `web`;
  `mcp__*` `mcp`; any other `other`.
- **A tool's result**: a `user` frame that is not a replay, with `tool_result` blocks: a
  `tool` row `{item, call, tool, phase: "completed", output, error: is_error}` per block, by
  its `tool_use_id`, of a tool use of the turn.
- **A failed call** (s6, P5): an `assistant` frame with `error` is the CLI's message, not
  the model's: never `ModelOutput`, no `message` row, and no notice. Its words are the
  turn's `result`'s, which says them (5B.1). Its error class belongs to this turn alone (5B.4). Where the words were, in every failed turn
  measured on 2.1.340:

  | Case | The error frame (`error`: its text) | The `result` |
  |---|---|---|
  | s6, 429 | `rate_limit`: "API Error: Request rejected (429) · …" | `is_error`, `errors` null, `result` the same text |
  | s6, 401 | `authentication_failed`: "Failed to authenticate. API Error: 401 …" | the same |
  | s6, 529 | `server_error`: "API Error: Repeated 529 Overloaded errors. …" | the same |
  | s6, 200 then an error event | `server_error`: the same as 529's | the same |
  | p5, 529 | `server_error`: the same as s6's | the same |
  | sa, three actions | none | `is_error`, `errors` ["Auto mode could not check some actions Claude tried, so they did not run: Bash. … [auto_mode_unchecked]"], `result` the model's last text |

- **What runs in the background** (3.3): `system` `background_tasks_changed`, which the CLI
  sends with the whole list at each change, also in a turn it began itself. The adapter counts
  the entries of `task_type` `local_bash` without `ambient: true` (the CLI's own), and the text
  is the first `description` that is not blank. The list is in the order the commands started;
  when the model gave no description, the CLI puts the whole command there (s9, 2.1.354). The frame stays an `other` row. **A frame with no list that
  can be read is no empty list**: the log says so, with nothing of the frame, and nothing is
  shown until the next list.
- **Read for nothing**, each kept as its frame's row: `system` `status`, `api_retry`,
  `thinking_tokens` (4.3); `stream_event` `message_delta`, `message_stop`; the receipts of `interrupt`.
- **What the adapter does not know**: any other frame, type or subtype is an `other` row
  `{native: the frame}`; a line that is not JSON is one with its text. So is a frame that
  cannot be named from what was shown before it: a stream event, an `assistant` frame or a
  tool's result with no turn of ours open (a turn the CLI started by itself; after the
  turn's `result`), an `assistant` frame or a delta with no block open, a tool's result of a
  tool use not reported started. Every top-level `result` follows 5B.1's turn-end rule.

### 5B.4 When Claude cannot be used now

**The user, 2026-12-13**: "needs you" must tell the user both when Claude's
sign-in expires and when its quota runs out; each is a row there (page.md 7.2).
Agents with waiting work go on after sign-in, or once the quota is back
(runtime.md section 6).
The quota message to the responsible recipient stays (chat.md 7).
What to do after model output remains open.

**Only before the first `ModelOutput` of this turn and without an interrupt.**
A failed `result` (5B.1) gives `Unusable` of that turn before `TurnEnded` in two cases.
Once the adapter has written an interrupt for the turn, even a plain failure
sets no mark and leaves no message to retry for that turn. A non-error
`assistant` in this turn also rules out both the mark and the rewind, even
if its block start was missing and the frame goes to an `other` row.

The words, if any, go with the fact and decide neither case. The manager chose
one error notice per mark, on the first failure with words. A wordless failure
can change the reason and starts a new mark when it does. After a notice,
retries of that reason add none until the reason changes or the model gives
output. The raw result stays in the agent's file.

- `sign_in` for `assistant.error` equal to `authentication_failed` when the
  `initialize` reply named `firstParty` in `account.apiProvider` and no key source
  in `account.apiKeySource`. This includes a missing login. A refused key stays
  an ordinary failure. Bearer tokens and cloud providers were not measured.
  A missing or different provider leaves an ordinary failure.
- `quota` for `assistant.error` equal to `rate_limit` with a `rate_limit_event` in
  the same open turn whose `rate_limit_info` has `status: "rejected"` and any
  nonempty string `rateLimitType`. The event keeps its `other` row. An unnamed
  rejection, a warning or a retry alone gives no mark.

The turn's end discards both the class and the rejection. After model output
the message has taken effect. A failure still shows the notice and sets no mark.
A lifecycle `cancelled` after the result gives nothing.

**Recovery** follows decisions 177 and 182 (8.2). For both reasons `ask` is false.
At the minute or a message's arrival the sidecar tries the oldest waiting message.
Its first model output clears this agent's mark alone. With no message it tries
nothing. While Claude retries internally there is no failed result yet and no mark.

**Taking back the failed prompt.** The manager chose the following rule for both
reasons. At the failed result, before giving `TurnEnded`, send `rewind_conversation`
with just `target_message_uuid` of that write. Do this only in the two cases above,
including the first prompt on start or resume and a prompt after a stop or an
ordinary failure. The core begins no later prompt while the turn is open.
The failed turn and the message's return to the queue stand either way.

Match the reply by request id. Require success, `rewound: true` and
`removedUserMessageUuids` exactly the one target. Ignore the length of
`firstRemovedUuids`. The manager dropped the check of earlier answers because
a plain rewind removes the target and what follows it, as measured below.
Give `Reverted` for the ended turn on that evidence. The reply determines
whether to go on rewinding. It comes too late to prevent the removal.
The manager chose to hold the next prompt's write until the reply or the
second minute tick after the request (8.2), whichever comes first. The first
tick can follow the request immediately. On any other reply to this request
or no reply by then, log in the host, disable rewinds for this generation
and accept the cost of copies. A late reply only logs the rewind flag and
the number of user messages removed. A prompt already begun is released once.
Otherwise the usual minute rule applies. A stop of that prompt waits for
its `started` as in 5B.1.

**Measured** with Claude Code 2.1.346 and 2.1.354 in both launch modes against the
Linux fixture ([accept-ec2.md](accept-ec2.md) section 9). A replacement login worked
in the same process. Without rewind three failed writes left three copies in
the next request. With `if_unanswered: true`, 2.1.354 refused every rewind and
2.1.346 removed even an answered prompt. After an answer in the same process,
all twelve plain rewinds of authentication failures passed the checks above.
The first in each group listed an extra internal UUID in `firstRemovedUuids`.
The next request had no old copy and the retry had one. In a further run
all four fresh and four resumed first prompts passed the checks. Each retry
carried one copy. Each resumed retry also carried the earlier prompt once,
and the reply named the first process's answer.

In all four groups a plain rewind followed by a restart left no copy of the
failed prompt in the resumed request. Without rewind the same request carried
one copy. Both requests kept the earlier answered prompt. The failed prompt
was still on disk before and after resume.

Whether a later resume could bring that copy back was not measured.
Rewind after a quota failure, after output, after an answer with several
blocks or tools, and after an intervening turn started by the CLI was not
measured.

The stand-in supplied `five_hour`, `seven_day` and an invented `xyz_week`, the
reset times and "scripted limit". Each name came through as supplied. The real
server's names and words were not seen. Plain 429s gave the same error class
without a name. Consecutive `get_usage` calls could return
stale usage or nothing. Freshness after a minute and the user's own login were
not measured.

### 5B.5 What N3.1 and N3.2 changed in what the user sees

1. A stop while Claude waits for the model's first words takes effect at once (5B.1, the
   turn begun).
2. A message never joins a turn already running (`later`).
3. A turn Claude starts by itself shows the agent idle (5B.1; the manager's decision).
4. The manager's original rule on errors changed for sign-in and quota before model output (5B.4).
5. An agent that never got a message starts a new conversation on restart.
   When Claude reports a missing conversation and the data service records it,
   the agent starts again automatically with a new conversation (5B.2).
6. A turn Claude marks as an error is a failed turn with Claude's words, also when the model
   answered in it (its message still took effect).
7. A Claude approval is a card of a new kind, `tool`, with three actions: run it, decline,
   stop the turn: the same ids, and so the same words, as Codex's approval where they mean
   the same. No "always allow" and no "for this session" (5B.7; the manager's decision).
8. When the user declines or stops, the model is told "The user declined this action.",
   the same for both (the manager's decision).
9. A question card says whether a question takes several choices (`multi`) and always
   allows a typed answer; several answers reach Claude joined by ", ". The card offers one
   choice where `multi` is false; the data service's check is unchanged (the manager's
   decision).
10. An MCP server's form is refused with the same shown notice as Codex's, and its server
    is told `cancel`, where Codex's is told `decline` (the manager's decision).
11. A denial Claude reports is a shown warning in Claude's words; no card and no retry (the
    manager's decision).
12. Under `auto` a Claude agent asks only for an ask rule of the user's or the project's
    settings, a question, or an MCP form; a command the prompt asked for runs with no card
    (5A.3 row 8). A user who wants a card before some commands puts ask rules in their own
    Claude settings (s4). Said in the getting-started text at the cutover, not before (the
    manager's decision). **The user, 2026-12-12 («a»): a Claude agent goes on reading the
    settings and hooks of the folder it works in**, as it does today; workriver fixes no
    settings sources for it ([permissions.md](permissions.md) 1.1).
13. A request Claude withdraws (at a stop) closes its card as withdrawn by the harness, the
    general sentence of 5.5.

No product start runs an adapter before the cutover.

### 5B.6 The evidence

- **Lines** (`tests/claude.rs`): the adapter and the real core a step at a time, each line
  in a shape a checked point of 5A showed, or the vendor's schema where its case says so.
  Evidence of the adapter's rule, never of Claude.
- **Real, the product** (`tests/claude/product.rs`, `p1` to `p10`, ignored, run by name with
  `CLAUDE_BIN`): the adapter from the table and the real core over a real file, made in the
  host's order (`Rig::hosted`), on the real binary's pipes, against the stand-in, under the
  rule of 5A.2 with a temporary `HOME` and `CLAUDE_CONFIG_DIR`. Their verdicts are in
  `V2_1_340`, p10's in `REMINDER`, every point with counter rows in `every_case_can_fail`.
  On 2.1.340, all found:
  p1 one message of three blocks (up, the turn's end and usage, one effect, three items,
  the deltas); p2 a stop before the model replies and one while a block streams; p3 a resume
  (the command, "up" resumed, the conversation reaches the model); p4 a session never given a
  message is not resumed (5B.2); p5 a failed call (529, overloaded): a failed turn, no
  output, the CLI's words once, from the `result`; p6 `auto` unable to check an action: a failed turn with
  Claude's words, no request, and the denial a shown notice; p7 an ask rule's request
  answered accept, decline and cancel; p8 a question of two, one a multi-select; p9 a
  request open at a stop (5B.7).
  On 2.1.354, p1 also checks a start without `--model` with Haiku in Claude Code's
  settings. The list's default was Opus. The launch names no model and the state at
  `system/init` names Haiku. p10, on 2.1.354 alone: the sentence after a compaction (5B.1).

### 5B.7 Requests (N3.2)

`src/adapter/claude/requests.rs`. The shapes are the vendor's schema,
`@anthropic-ai/claude-agent-sdk` 0.3.337 (`SDKControlRequest`, `SDKControlPermissionRequest`,
`PermissionResult`, `SDKControlCancelRequest`, `ControlErrorResponse`,
`SDKPermissionDeniedMessage`; `AskUserQuestionInput`, `AskUserQuestionOutput` in
`sdk-tools.d.ts`), quoted in the module, as the cases of 5A showed them on 2.1.340.

**When a request reaches workriver at all, under `auto`** (5A.3 rows 7 to 10). Measured: a
tool call that matches an ask rule of the user's or the project's settings (s4); the model's
`AskUserQuestion`, with no rule (s4, s8); an MCP server's form (s12). Measured to give **no**
request: an action the classifier must check, with no classifier reachable (sa: a
`permission_denied` notice); a deny rule (l2: an error tool result alone); commands the user's
prompt asked for, also destructive ones (l1, l4, l4b: they ran). The schema names other
`can_use_tool`s that were not measured (the classifier handing a call to a person; the request
at auto mode's limit of blocks in a row; a hook's `ask`; a sub-agent's): each would arrive as a
`can_use_tool` and is read as every one is, whatever its `decision_reason_type`; nothing of its
own is built for any of them.

| The CLI's frame | The adapter | Rests on |
|---|---|---|
| `control_request` `can_use_tool`, any tool but `AskUserQuestion` | A request of kind `tool`: `item` the tool use's (its `assistant` frame came before it, s4), `turn` the open turn of ours, `summary` the command (`Bash`: s4); for a tool of kind file its `file_path` when the input has one (`Write`: s4; `NotebookEdit`'s is `notebook_path` in 0.3.337, so its summary is the tool's name); else the tool's name; `why` `decision_reason`, `why_kind` `decision_reason_type`; `native` the frame; `holds` (the CLI waits: s5, s8). Options `accept`, `decline`, `cancel`, the same ids and so the same words as Codex's approval where they mean the same (the manager's decision): accept runs it; decline does not, and the turn goes on; cancel does not, and stops the turn (s4) | s4, s5 |
| `can_use_tool` of `AskUserQuestion` | A request of kind `question` with the flat form of 5.5: each question by its position from `"1"` (Claude gives none; the schema's one to four), its `header`, its text, its choices with their descriptions, `other: true` (the schema: "There should be no 'Other' option, that will be provided automatically"; s8 took a typed text), and `multi` from `multiSelect`. `summary` the texts joined by " / " | s4, s8 |
| A `can_use_tool` the schema's types do not read in, decoded in one place: `tool_name`, `input`, `tool_use_id`; for `AskUserQuestion`, one to four questions (`@minItems 1`, `@maxItems 4`), each `question`, `header`, two to four `options` (`@minItems 2`, `@maxItems 4`) with `label` and `description`, `multiSelect`, and the questions' texts distinct, since the answers go back keyed by text ("question text -> answer string", `AskUserQuestionOutput`; the schema says nothing more of equal texts) | Denied at once, the measured refusal of a tool: `{behavior: "deny", message: "workriver: not supported"}` in a success reply (s4: a deny is not run, and the turn goes on), its frame an `other` row, the shown notice of the next row. No card that the schema excludes or that would lose an answer, and nothing unmeasured written at a tool's gate | s4; the schema |
| `control_request` of any other subtype (s12: `elicitation`, an MCP server's form) | Refused at once: an error reply (only here: s12 measured it for `elicitation` alone) (`{subtype: "error", request_id, error: "workriver: not supported"}`), the frame an `other` row, a shown notice "the agent asked for something workriver cannot show: <subtype>" (Codex's words, one function). No request. s12: such a reply reached the server as `{action: "cancel"}`, and the turn completed. **The manager's decision**: Codex declines an MCP form in the server's own words (5.5); Claude's measured refusal is the error reply, which its server reads as a cancel; a `decline` reply was not measured, and is measured only when MCP forms are built | s12; the schema's `ControlErrorResponse` |
| A `control_request` with no string `request_id` | Its frame, an `other` row; nothing can be addressed to it | the schema |
| The answer | One `control_response` `{subtype: "success", request_id, response}`. `accept`: `{behavior: "allow", updatedInput: <the request's input as parsed>}`; `decline`: `{behavior: "deny", message: "The user declined this action."}`; `cancel`: the same with `interrupt: true` (the sentence the manager's decision; s4 also took an empty one). The record keeps the option's payload without the input; the adapter adds the input it kept. A question: `{behavior: "allow", updatedInput: {questions: <as parsed>, answers: {<question text>: <its texts joined by ", ">}}}` (s4, s8; the schema: "multi-select answers are comma-separated"). It is a reply with none to come: the core settles it at its write done (5.5, rule E). A cancel's deny with `interrupt` marks the turn stopped by us, so its `error_during_execution` is `Interrupted` | s4, s8 |
| `control_cancel_request` | `Resolved` for the request it names (5.5's tables: `withdrawn` with no answer begun; the answer `effect` when one is begun). One that names no request of ours: its frame row alone | s5, s8 |
| A success `control_response` naming a request of the CLI's (our answer, echoed back once, s4) | `Resolved` for it: the frame that ends it (rule E's `Requests`, as Codex's `serverRequest/resolved`); the core finds it settled at the write and moves nothing. Matched after our own control ids, which the CLI's ids never take (s4). An error `control_response` naming one was never measured and ends nothing: its frame, an `other` row | s4 |
| `system` `permission_denied` | A shown notice (`warning`) in Claude's words: `<tool_name>: <decision_reason>`, else the `message` the model got. No request and no card: nothing waits on it, and no operation allows a retry (section 10). One that does not read in: its frame, an `other` row | sa; the schema |

Not built, and why: an "always allow" or "for the session" option (`permission_suggestions`,
`updatedPermissions`: none offered in what was measured under `auto`); an MCP form's card
(decision 91); a card or a retry for a denial; reading `requires_user_interaction`,
`default_to_no`, `classifier_approvable`, `suppress_always_allow_rule`, `title`,
`display_name`, `description`, `blocked_path` (not measured; kept in `native`); a sub-agent's
`agent_id` as `source`; `AnswerRefused` (nothing replies to a reply). `decision_reason` may
carry ANSI escapes (the schema); it is passed as it came, and the page shows it as text (the
manager's decision). A stop of a span that holds requests only stays to do (4.5): on 2.1.340
every request measured came inside a turn of ours, and an interrupt cancels the open requests
itself (s5, s8).

**What the page gets** (P6's card): a `request` of kind `tool` with the three options, or of
kind `question` with a form whose questions carry `multi`; a `notice` for a denial and for a
refused request. The data service's check of a form's answer is unchanged (it takes one text
or more for any question); the card offers one choice where `multi` is false (the manager's
decision).

## 6. Close, sweep and leftovers

### 6.0 Two rules, and what follows from them

Everything in this section that can end a process follows from two rules. A case that
seems to need a rule of its own shows that one of these is read wrongly.

**Rule A. Ownership is proved, never matched.**

1. **A tie is a fact that was read when it was true.** A process is taken into a set
   only by a fact about it that the kernel gave, or that our own process wrote, at a
   moment when the fact could not be otherwise:

   | Tie | True at the read because |
   |---|---|
   | **We made it** | It is the child the reader holds unreaped (the harness for its sidecar, a sidecar for the machine service). Or its identity was written down by the one who knew it, when it was true, under the agent's lock (rule B), with the start number and the boot: the harness's in `harness.json`, by the sidecar that made it; **the sidecar's own in the lock's file, by itself, as the first thing it does with the lock it was born holding** (2.3) |
   | The parent chain down from the harness | The harness lives: each link is taken with its start time and read again after its child |
   | The harness's session | The sidecar holds the leader unreaped: the number is the leader's pid |
   | A marker | The value is read from the process's own environment at this scan, by a complete read (item 4): ours, exactly. Only for a process no other tie takes |

   **A number that only matches proves nothing**: a recorded pid without its maker's
   record, a time that lies before or after
   another. A process found only so is reported `unverifiable`, which shows it to the
   user, and is not signalled.

   **What proved the tie is asked once, when the process is taken into the set**: a set's
   own TERM may end the process that proved it (a session's leader), and what was taken
   while it lived is still ended. A process first seen after the tie's condition has
   ended is not taken; **one first seen at a later moment while the condition holds (the
   harness held: its tree, its session) is taken by that tie, at a rescan as at the scan,
   by the one admission of both, and is not asked for its environment**. **What the candidate itself must still show is read again before
   each signal, and this is the whole list**: its identity (item 3) and account; that it is
   not the machine service the scan named (item 2); and what it was taken by, where that is a fact of
   the candidate's own: its own session for the session tie (a process can leave a
   session and keep its pid), and the marker's value for a process a marker admitted. Any
   of these that fails, differs or cannot be read: no signal, `unverifiable`, with which.
   **A process the tree or a session ties is never asked for its environment** (the user's
   decision 154), neither when it is taken nor at a send, and neither are its ancestors.
   One tied by the harness's tree whose chain to the harness cannot be read to its end (a
   parent the listing does not show among them) is `unverifiable` with why, never left out;
   one that started before the harness does not stand under it. **Only an entry of a set is signalled**: the
   send takes the entry, so the held child is the one its tie names and the proof is the
   entry's own ties, never one handed in.
2. **What is in the agent's tree or held session is the agent's** (decision 154): a
   workriver the agent started under itself, on another data directory, and everything
   that started are ended with it. **Two things alone speak against a process, both by
   identity (pid, start, boot), never by an environment**: being this data directory's
   machine service, or standing under it; and being the process that acts.
   - **The machine service is a named identity**: it writes its pid, start and boot into
     `<data>/lock` once it holds that lock (2.1), into exactly that one file as a sidecar
     does (2.3, item 2: one name, no link, the same before and after). Whatever builds a
     set reads it there once its listing is made, and the deadline is asked before that
     read, between its calls and after the last of them. **The read has a quarter of what
     is left of the close's time, one point in time taken before the read is started**: an
     answer is taken only when the read ended by then (the read stamps the moment it ended),
     however soon after it is received; one that ended later, or has not ended, is a machine service
     that could not be read (nothing but the held child is sent to). **An end has one reader
     of it**: a close that joins an end already under way (2.8) reads by that end's reader,
     and while a read of it still hangs no other is started, so the close keeps the rest of
     its time for its sends; once a read has ended, the next is a fresh one. No hold is
     started after the deadline, whatever the read took. One that names a process no longer
     there names nothing. **It is this data directory's machine service and no other.**
   - **The deadline's unit is one read: one call of the process table** (a listing, a row,
     an environment, a hold, a signal), asked before the read begins and never between the
     system calls one read is made of (macOS's whole table: its size, then its rows, is one
     read). What a read begins anew is a new read and is asked again: the whole table asked
     again because it grew, the fallback to this account's rows, each row of this account a
     listing reads.
   - **"Under it"** is read from the scan's one listing, with nothing read again. **The
     listing holds a row of every process the system shows, whatever its account**: of
     another account's process its pid, parent and start alone (macOS: `KERN_PROC_ALL`,
     which an account may read of other accounts' processes, where `proc_pidinfo` is refused;
     Linux: `/proc/<pid>/stat`), and nothing else of it is read, no environment, no
     descriptor, no session, group or state, in the listing and when its row is read again
     for a chain; it is never a candidate and never signalled. **Wherever a row is used its
     account is asked first**: a row of another account takes nothing, and an entry whose row
     turns out another account's (the same pid and start) is `unverifiable` and is held, read
     and signalled no more. A row of another account that cannot be read is a hole in the
     listing, never its failure; one of this account that cannot be read fails it. Only a
     refusal of the whole table for permission (macOS `EPERM`, `EACCES`: a sandbox) gives
     this account's rows alone; any other failure of that read fails the listing. A process is under the machine service
     when its parent chain in those rows reaches the machine service, **found by its identity
     whatever its pid** (a machine service that is pid 1 in a container is still found), before it
     reaches this launch's own sidecar, the held leader while it is held, or the root (pid
     0, or a pid 1 that is not in the listing and is not the machine service). A process never
     enters a subtree after its start (an orphan is given to an ancestor: init or a
     subreaper), so what the listing shows of an identity stands for it at every later
     moment. **Under the machine service is known, or it is unknown, and unknown is never
     "outside"**: a process whose chain passes `login`, `sshd` or `sudo` has a known
     answer, its chain read through their rows to the root or to the machine service; a parent that
     is not in the listing (the system shows no row of it: a sandbox that refuses the whole
     table, `hidepid` on Linux, or one gone between two reads), a parent row that started
     after its child's (the chain changed between two reads of the listing), or a chain the
     rows do not end, makes the answer unknown, and a tied process whose answer is unknown is
     `unverifiable` with why and not signalled, at the scan and at every later moment's;
     the held child alone is exempt (the sidecar made it). The walk costs no read: at most
     as many steps as the listing has rows, each a lookup in it, and no environment.
   - **Before each send the machine service is read again**, and it must be the identity the scan
     named: with none named, or another, nothing but the held child is sent to, and the
     outcome says `incomplete`.
   - **What this does not cover, stated**: an environment is never evidence against a
     process. A process of another start that is in this agent's tree or held session is
     ended with it.
3. **An identity is read again at the signal, in a form that survives reuse**: pid, start
   time and the boot.
   - **The boot is the system's name for this run of the machine, one that does not move
     with the calendar**: on Linux the content of `/proc/sys/kernel/random/boot_id`; on
     macOS `kern.bootsessionuuid`. (Not the boot time: on macOS it is recomputed when the
     clock is set.) An identity under another boot names nothing. **Assumed**: the
     machine service, its sidecars and the data directory stay in one view of the system's
     processes and clocks; a data directory carried into another container proves
     nothing there.
   - Linux: the process is held by a pid descriptor from before the read to the signal,
     and the signal is sent through it. Where the system gives no descriptor, nothing is
     sent and the process is `unverifiable`: there is no send by number.
   - macOS has no such hold for a process that is not one's own child. A child held
     unreaped is held, **and only until it is reaped**: held and reaped are two facts from
     the wait on, every reap and every signal to the child take one lock, and a child that
     was reaped, or whose wait failed, is sent nothing more. For any other process the
     read and the signal are two adjacent calls, after everything else of the send.
   - **A held child's pid is a fact only while it is held** (both systems): what the pid
     ties (its session, its group, the parent chain under it, and where a chain stops
     short of the machine service) is read under that lock while it is held; once it is reaped, or
     its wait failed, it ties nothing new and bounds nothing. What it tied while it was held
     stays tied, each process by its own identity. **A wait that failed is no exit**: that
     child is `unverifiable`, never `ended`, and is waited for apart, never on the loop.
     What of its own took it (its marker) still takes it,
     its start known: it is then read and sent to as any process is (its identity, a hold
     of its own), never as the child it was; a later scan looks at it
     again for that. **A stated limit**: the process would have to exit, and its number be given
     to a new process of this account, between the two.
   - **The identity is assumed, a boundary stated by the manager's decision of 2026-12-13 on the two reviews of the close fix (6.1.1) (text only)**: the same pid, the
     same start time and the same boot are the same process. A table that shows two
     processes so (a test's scripted table can: after the listing, the candidate's row
     read again with the same pid and start, its parent now the machine service and its
     session the harness's) is taken as one process that moved, and the later read decides:
     with the start changed nothing is sent, with it kept the TERM goes. It has not been
     seen on a real kernel, and a process cannot move into another tree. Covering it
     would need a stronger identity, a design of its own, not built.
4. **A read keeps its answers apart, and one that failed is never an answer.** An
   environment is read only to admit a process that no other tie takes (item 2), and
   **only a complete, unambiguous read that shows the value admits**; **a read that shows
   a name asked for twice with two values, or not as text, shows no value for it and
   admits nothing**; anything else
   (refused, withheld, empty, cut, read more than one way, not shown now, failed, a record
   whose completeness cannot be shown) admits nothing, and the process is not listed as
   ours. A process a marker admitted is read again before each send and must show the same
   value by the same standard, else it is `unverifiable` and not signalled. Per system:
   - **Linux**: `/proc/<pid>/environ`. Complete when it is not empty and ends where its
     last variable does (the NUL). Empty is shown by an empty environment, by an exec
     before and while its tables are written, and by a process ending; `EACCES` or `EPERM`
     by a process that is not dumpable, another account's, one ending, a zombie, a kernel
     thread: none admits. `ENOENT` or `ESRCH` with the row gone is "gone".
   - **Linux, a zombie leader**: a process's first thread that has exited while another of
     its threads runs shows `Z` in `/proc/<pid>/stat`, with two threads in the same
     record's `num_threads` (measured: state `Z`, `Threads: 2` in `status`, which gives the
     same count). The process has ended when it is `X`, or `Z` with no other thread; a `Z`
     leader with other threads is a live process (listed, never "ended"). The count is read
     from the `stat` record the row is read from, whatever bytes the name holds.
     A record that cannot be read (Linux prints one with parent `0`, group and session
     `-1` and zero threads during [task release](https://github.com/torvalds/linux/blob/v6.8/fs/proc/array.c#L467-L611),
     a behaviour the manual does not promise) is checked against the process directory
     once: the process is gone only if the directory is, since [another thread can take
     over the same pid on exec](https://github.com/torvalds/linux/blob/v6.8/fs/exec.c#L1100-L1172).
   - **macOS**: `KERN_PROCARGS2`, read in one call into a buffer larger than the system's
     bound (`kern.argmax`), so that one cut short (the system then gives the end of the
     region and loses its start) is known. **Complete only when the environment's end is in
     the record**: the variables, each ended, then the empty string after the last one
     (measured on macOS 26.7.3: before the strings the system adds after the environment;
     an empty environment is that empty string alone). The system withholds an environment
     (`sysctl_procargsx`'s `omit_env_vars`: a restricted process, the system's own binaries
     among them, read by another process without the entitlement, with SIP on) by cutting
     the record after the arguments, and may cut it later than they end; either way the
     environment's end is not in it, and nothing is admitted.
     **Where the arguments begin**: an empty first argument is a NUL just like the
     padding after the path. The padding is the system's alignment of the path to the
     process's pointer size, an implementation fact of the system, not a documented
     guarantee: XNU `exec_extract_strings`
     ([kern_exec.c](https://github.com/apple-oss-distributions/xnu/blob/xnu-12377.1.9/bsd/kern/kern_exec.c#L6052-L6065),
     with `ip_strspace` set to `NCARGS + PAGE_SIZE` at
     [L576](https://github.com/apple-oss-distributions/xnu/blob/xnu-12377.1.9/bsd/kern/kern_exec.c#L576)):

     ```c
     int new_ptr_size = (imgp->ip_flags & IMGPF_IS_64BIT_ADDR) ? 8 : 4;
     ...
     /*
      * Adjust space reserved for the path name by however much padding it
      * needs. Doing this here since we didn't know if this would be a 32-
      * or 64-bit process back in exec_save_path.
      */
     while (imgp->ip_strspace % new_ptr_size != 0) {
         *imgp->ip_strendp++ = '\0';
         imgp->ip_strspace--;
         /* imgp->ip_argspace--; not counted towards exec args total */
     }
     ```

     Measured on macOS 26.7.3: the path, its NUL and the NULs after it came to a multiple
     of 8 every time: `/bin/sleep` (10 bytes) 5 NULs after its own, `/bin/bash` (`/bin/sh`'s
     image, 9 bytes) 6; and a program of ours (a 64-bit process) at paths of 59 to 66 bytes,
     every length modulo 8, each started with `argv[0]` `"name"` and with it empty: with a
     name, exactly the alignment's NULs (4, 3, 2, 1, 0, 7, 6, 5; none at all at 63 bytes,
     where the empty `argv[0]` then follows the path's own NUL directly); with it empty,
     exactly one more. So the pointer size is read from the process's own record
     (`P_LP64`), and the record's one reading is the one whose padding is that alignment.
     **A record that fits no alignment** (fewer NULs after the path than it asks) is read
     each way its NULs allow (each count of leading empty arguments, at most `argc`), and
     shows an environment only when every reading gives the same complete one.
     `EINVAL` (another account's process, a zombie, a process not there, one whose task,
     map or stack is not available in an exec or an exit, measured) and `EIO` (an exec
     replacing its memory, measured) show nothing; `ESRCH` with the row gone is "gone".
   Every other error, and a record that cannot be parsed, is a failed read: it admits
   nothing either, and at a scan the process whose environment could not be looked at is
   named in `incomplete`. **What an
   execution needs and could not read has two outcomes, and no third:**
   - **`failed`: it could not establish that it may act or look at all.** The boot (nothing
     compares), the table as a whole, the lock's file or the fence (rule B), its own
     record. Nothing is signalled, nothing is `done`, it is asked again after the pause,
     and nothing that waits for it goes on: a spawn waits, up to its launch's deadline.
   - **`incomplete`: it had its right and looked, and one thing it would have looked by is
     missing.** For a sidecar's
     close, the machine service's identity (nothing but the held child is signalled). It is
     `done`, says by name what was missing beside the three lists, is not asked again, and what waits for it goes on: decision
     144's "what cannot be ended does not stop the spawn, and is told" covers what could
     not be looked for in the same way.

   An execution never reports as one that looked everywhere and found nothing unless it
   did. **That a start never ran is known only from evidence**: its launch's record
   in `machine.sqlite` is there and not marked (rule B, item 5). A start that is
   marked, or has no launch record, may have run, and is looked for by its marker, or by the `harness.json` record:
   **which processes a dead start left is never judged from the rows it wrote in the agent's
   file** (the user's decision of 2026-12-06, «b»; of that file the agent's next start reads its
   entries, [delivery.md](delivery.md) R7, and a resumed session's guide rows, 5.1; nothing else of a dead start). `harness.json` and `launch.json` are records of processes and are read as before.
5. **One process a signal.** A group is a way to find processes, never a thing to signal.

**Rule B. One hand per agent on its processes: whoever holds the agent's instance lock.**
The lock is `<data>/agents/<agent id>/lock`, an exclusive lock of the open file (`flock`),
so it passes to a child with the descriptor and lives as long as any holder of that
descriptor does.

1. **A sidecar is born holding it.** The machine service takes the lock before it writes
   `launch.json` and starts the sidecar with that descriptor (2.2). The sidecar holds it
   through its last act, whether the machine service lives or not. **A free lock proves
   that no sidecar can still act for that agent.** Its process may still be exiting
   when the lock comes free (6.4). A held one that the machine service does not hold itself is a
   live sidecar **when the lock's file names it and that process holds the lock's
   file**: the sidecar's identity, written by itself (rule A, item 1), a live process,
   of the start `launch.json` names, with a descriptor of that file open (the
   record alone is one reading of a file; the descriptor is a fact of the kernel about
   that process, and nothing but the sidecar keeps one, item 1's marking).
   Otherwise it is "held, by nothing identified", which is `NotKnown` and no more: the
   descriptor is marked to close at an exec from its creation, in the machine service and again
   in the sidecar before either starts anything, so the only other holder there can be
   is a child of one of them between its fork and its exec, for that moment (2.2). The
   live sidecar is the hand: its close (6.1) signals what its launch ties.
2. **The machine service signals what a sidecar could signal only while it holds the lock itself**:
   the harness a dead sidecar recorded (6.5); what carries the marker of the start
   `launch.json` names. What carries the exact marker of any other start is in no
   sidecar's set (A2 drops it from every close), so the lock says nothing of it, and the
   machine service ends it under item 4 alone.
3. **From the sweep before a spawn to the spawn, the lock is not let go.** Every spawn
   has that sweep (section 9; for a first start it names nothing and ends at once):
   the execution takes the lock, the runtime keeps it when the sweep has ended, and the
   sidecar inherits it. No start and no sweep of workriver's can come in between. **That
   is all the lock excludes**: a process an earlier start left can still start
   another after the sweep's read; one that shows a marker is in the next list, one that
   shows none is not found (6.1's stated limit). **From the moment that sweep is asked
   until the spawn is made or the launch has failed, the runtime answers `NotStarted` for
   that start** (2.6, 2.2: the launch state), whether it holds the lock yet, the sweep
   is still put aside for it (item 6), or its record could not be written.
4. **In the machine service, one execution at a time per agent, and one per action id; one worker
   ever passes an action's `possibly_issued`.** One asked for again while it runs starts
   nothing; its end comes. **The record (`machine.sqlite`) is the action**: the target it
   was first asked with, its stage, and its outcome. **It is found by its id alone** (one
   row per id, the record's key), before anything else: its kind, start number, agent and
   entries come from it, and the request's only make a record that is not there. **A
   request that names another kind, start number, agent or entries than its record is
   answered from the record**, never refused, the same for every kind: what the runtime
   reports of it (the `Swept`'s agent and start number, the launch it holds as not started)
   is the record's. The launch's state is no record's: it is set by the ask, the spawn and
   `kill` alone, and only moves forward (2.2). Every asked id has a record, an empty list's too, so its receipt cannot be
   replaced, and **every end of an action is recorded**: a sweep before a spawn whose launch
   was told off while it was put aside, or that found a start since, ends `done` as
   superseded, so its id asked again is answered, never carried out. By its stage: `accepted`, nothing was sent, and whoever is
   asked carries it out; `done`, it is answered from the record; `possibly_issued` with no
   worker of it running (the machine service stopped, a panic, the write of `done` failed), nothing
   is read or sent: it becomes `done` with the outcome written beside the mark, for good.
   **The mark is written once, before the first signal, with the outcome the action has if
   its worker is never heard of again**, made of the decisions already taken: each entry it
   was about to signal `unverifiable`, "interrupted: it may have been signalled"; each entry
   it had already decided not to signal with its own reason; each entry not decided yet
   (a later agent's of a list) "interrupted" as well; and `incomplete`, "interrupted". Ending it is one update: no
   table read, nothing parsed. Who still wants the effect asks under a new id, which reads
   the machine afresh. No instance of the machine service is recorded: the stage decides. **What the
   user sees of it**: after a machine service crash in the middle of a sweep, a process that ignores
   TERM stays until the user ends it from the list (6.3, 6.4) or the agent starts again
   (the sweep before that spawn reads every start below afresh). The consumer keeps
   no memory of sweeps: the rows say what is owed, the runtime says what runs.
5. **A right is fenced by the start number `launch.json` names**, which is the durable
   count of this agent's starts: it is written under the lock, before the sidecar is
   made. **The fence is a number wherever it can be read**: the start number in `launch.json`;
   and 0 when there is no `launch.json` **and no launch record of this agent is marked**
   (nothing was ever started here). No `launch.json` beside a marked record is a file
   that was lost: the fence cannot be read, which is `failed` and never 0 (rule A, item
   4), so a start that runs is not taken for an old one. It says "that start
   was published", not that a sidecar ran. **Whether one may have run
   is in that launch's record** (`machine.sqlite`: marked `may_have_run` under the lock,
   after all three syncs of 2.2 and before the sidecar is made): the mark is
   written before the child exists, so it proves nothing by being there, and **only its
   absence proves that a start never ran** (rule A, item 4). **The fence is read
   under the lock, in the one hold in which the action acts (item 4), and compared there,
   exactly; nothing of it is kept.** An entry of the list carries the fence it was read
   under, compared with that read: another number, a start has happened since, the right
   is gone, nothing is sent, and the outcome says `superseded`. The sweep before start g asks besides that the number is below g
   (any number below: a claim that died before it was published leaves the one before);
   a dead start G's close uses its lock-bound ties only when the number is G (below
   G, that start was never published and left nothing). A worker that was held up therefore cannot
   act on a later start.
6. **The lock is never waited for with anything held, and "held" is never "no right".**
   The machine service takes an agent's lock in one place, without a wait. Held by a sidecar: the
   execution is put aside until the lock's event (2.6: the one thread per agent that
   waits for it) and then tried again, so a sidecar that has said `stopped` and not yet
   exited delays its start's sweep and does not cancel it. **One put aside holds
   nothing: not the lock, and not the agent's turn** (item 4 is for executions that
   act), so the force-end that would free the lock, a close, or a later claim is carried
   out while it waits. O2 at the deadline ends the launch put aside and releases its
   two tokens without waiting for the lock (2.7). **The waiter's kernel wait obtains the lock only to let it go at
   once**: it never uses it and never hands it on; it wakes every one put aside, and each
   that is still wanted (its launch not failed or told off) asks for the agent's turn and
   tries the lock in it, then reads its right again (the fence); one no longer wanted ends
   there with nothing sent, and one that finds the lock held again (another took it first)
   is put aside again. Who is first is the turn's, not the order of those put aside.
   Held by the runtime's own execution: the next one of that agent waits its turn. The consumer waits
   for neither: `observe` tries; `kill` needs no lock for a child it holds. **The machine service
   uses an agent's lock only inside that agent's turn**, the look of 2.6 and 6.5
   included: a turn takes it, holds it, and its end lets it go, or keeps it for a spawn
   (item 3), in the one operation that ends the turn and reads whether the launch was told
   off. **A turn is an execution's or a reader's** (a look, the list: one read, nothing
   waited for in it): an execution waits for any turn; a reader waits for a reader's and
   does not wait for an execution's (the look is owed at that turn's end; the list says
   the machine service acts on the agent). So a reader that holds the turn and finds the lock held
   has found a holder that is not the machine service's, but for one instant: the waiter's, between
   its wait's return and its letting go, while it is said to run. **The list judges a
   held lock as it is**: the sidecar the lock's file names, holding the lock's file, is
   shown as the sidecar; a holder not identified while the lock's waiter runs is said as
   the machine service acting on the agent, and only with no waiter running is it "held, by nothing
   identified". The list never shows the machine service's own look, another list's read or the
   waiter as "held, by nothing identified".
7. **Every execution ends in exactly one event, whatever happened**, and one owner sees to
   it: what registers the action as running. A worker that could not be started, an
   error and a panic are three of its ends (`failed`: no `done` is written, and item 4
   says what asking again does).
8. **A deadline is a time kept with what it bounds** (2.7): the launch's is written with
   its action's record, in the boot's own clock, and read by whoever makes the spawn,
   with the lock held. At that time or after it, the launch is past it.

### 6.1 A close, at the sidecar

When it reads `close` (or a signal, 2.5). **A close waits for events, and has one short
forced end** (`T_close`, 5 s in all in the first version; decision 87):
each wait below ends as soon as what it waits for has happened (a process's exit), and
the times are only the latest moment for the next, harder step. A process that ignores
TERM gives no event, so this one deadline stays.

1. The close's entry is begun (a close is idempotent on its start). From
   here nothing of an entry is written to the harness; what the adapter writes to ask
   for its exit (step 4) is the one thing that still is.
2. What was tied to this harness process is settled when the process is gone
   ([delivery.md](delivery.md) section 5): a message, an answer or a stop begun and
   without its evidence ends `unknown`; an answer or a stop still to do ends `not_done`;
   **a message still to do stays to do** (decision 171). Then the span that was open
   ends `unknown`.
3. **A snapshot of the processes tied to this launch, taken now: before the harness's
   input is closed, while the harness lives.** One read of this account's processes
   (for each: pid, start time, parent, session, each process's own values from one call),
   with the rows of other accounts' processes for the parent chains alone (6.0, A2), and
   from it every process of this account that is tied in one of four ways:

   | Tied by | Is | Why it is certain | Measured in N2.0, for Codex on macOS |
   |---|---|---|---|
   | **Its parent** | A child of the harness, a child of such a child, and so on down | The harness is the sidecar's own child and is not reaped, so its pid names nothing else. A process's parent and start time come from one call. Below the first level a parent is taken with its start time and read again after its child: the same process still, so the child is its | The tool shell and an stdio MCP server are the harness's children; the tool's own process is the shell's |
   | **The harness's session** | Every process whose session is the harness's (`getsid`) | A process enters a session only by inheriting it, and the session's number is the leader's pid, held while the sidecar holds the leader | The MCP server: yes. **The tool shell: no, it leads a session of its own** |
   | **Its marker** | A process neither of the two above ties whose marker, by a complete read, is this start's (6.2) | Only the harness's start gives that value | The tool's process: read. The MCP server: none (the adapter forwards no marker to it, 6.2). **The tool shell: withheld** |

   Each is kept as (pid, start time) with the ways it is tied. **The parent relation is
   there only now**: a process whose parent has exited has parent 1, so once the harness
   is gone nothing says any more that the tool shell was its child, and a shell that leads
   its own session with its environment withheld would be in no list at all. **A process
   the first two ties take is not asked for its environment**, whatever it shows or
   withholds (6.0, A1, A2): a workriver an agent started under its harness, on another
   data directory, and its own sidecars and harnesses are in the set and are ended. **What
   rule A's item 2 drops is dropped here, from every tie at once**: the machine service, as
   `<data>/lock` names it, and what stands under it in this read. With that file
   unreadable the set is the held leader alone, and the rest of what was tied is
   `unverifiable` in an outcome that says `incomplete`. **When the harness is already gone at the close
   (2.8), the tree is gone with it and the snapshot is the marker alone**: the
   parent relation gives nothing, and the session's number is no longer held once the
   leader is reaped, so it ties nothing either.
4. **The normal exit first: the harness is asked to exit in its own way, and its input
   is closed**; nothing else is done while it ends. **How it is asked is the adapter's**
   (`leave`, section 10), not the core's: for Codex nothing is written and the closed
   input is the whole of it (measured, below). **`leave` is bounded** as 14.1.3's
   "`leave`, bounded" says: the core gives its bytes with the effect that ends the
   harness; the host writes them without waiting, after the fence and as its one write,
   and closes the input at the first of: written whole, the write failed, the harness
   exited, step 5's first moment; at each look the deadline is decided before the write,
   the first write included (the effect only hands the bytes over; the end's first look,
   due at once, writes them), so from the harness's exit or that moment on no byte of it
   is written, however writable the pipe has become, and none at all when that moment
   had come before the first look; after a write the fence cut in its middle it writes
   none of them; with none it closes the input at once; decision 93's "interrupt, input closed"
   names what a harness may need, and N3 says what Claude needs without changing the
   core (10.1, row 10, has the times a closed input alone took to end the direct CLI;
   what a signal does to it was not measured). Measured by the exit probe (Codex 0.172.0, macOS): the app-server exits 10 to
   22 ms after its input closes, with status 0, and with it go the foreground command
   and its shell and a ready stdio MCP server, none of them there 0.5 s later. A
   background job and a `nohup` job were not there to see: both were gone before the
   input was closed, when their command returned (Codex ends a command's process group
   at the command's end). **One thing outlived it: a
   process a command had put into a new session of its own**, alive at 0.5, 2 and 5 s.
   So a normal exit of the harness is not evidence that everything it started has ended,
   and steps 5 and 6 follow in every close. Not verified: Linux, a shell on a
   pseudo-terminal, other versions.
5. **The two moments.** While the sidecar holds the leader unreaped (`waitid` with
   `WNOWAIT`): at the leader's exit, or 1 s after step 4 began (the host had `leave`'s
   bytes, or with none closed the input; for Codex the two are one moment, as measured),
   TERM; 2 s after
   that, KILL to what is left. **Every signal goes to one process, and the group is
   never signalled** (6.0, A5): the machine service, or a process under it, may be in the harness's
   group (an agent that started this directory's machine service from its shell), and a signal to
   the group would reach it. (For
   Codex the group is the harness alone, measured; for Claude it holds the MCP servers,
   N0, which the session ties.) **A close taken while the end of 2.8 runs** adds what its
   snapshot took to that end's set, and **what it added has moments of its own, from the
   close**: TERM at once (the leader is gone), KILL 2 s after, **all within the end's
   deadline, which the close does not move**: the sidecar's one deadline is set when its
   first end begins, and a close that joins finishes by it, whatever is still there. Such
   a close gives no `leave` (there is no harness left to ask), and neither it nor
   `leave` moves that deadline. A
   member the earlier end could not verify and the close's read proves is signalled again
   by the close's moments, under the identity that read gave it, its boot included (one
   listed by its hold alone, when the table or the boot could not be read, knew none). **An
   identity under a boot that is not known, or another, is never `ended` on that**: nothing
   is sent to it, and it is `unverifiable`. Each moment's signal reaches a process once, so what had it in
   the earlier end does not have it again. **KILL is due a look (50 ms) before the
   deadline**, so that what it ended is seen gone by then; a look that comes late gives
   what is overdue and the end finishes at the deadline. **The deadline bounds the reads
   too**: it is asked before every read (one call of the process table, 6.0 A2): before the
   processes are listed and between the rows of this account they are read by, before the machine service's
   identity is read and between its calls (its open, its kind, its read; within its share,
   6.0 A2), before each process's reads (a parent chain's links, an environment, and the
   row read when an environment was not shown), before every send, after the machine service's read
   and before the hold, after its hold, before its environment's read and its last read and
   its signal, and before each read of the end's last looks (whether everything is gone,
   and the outcome). A scan past it reads nothing more and lets the leader's lock go; what it
   reaches unchecked is `unverifiable`, and the outcome says the time ran out and how many
   listed processes were not looked at. What the end already knows stays (a process seen
   gone, a held child reaped); what is still open at the deadline is not read again and is
   `unverifiable` ("the close's time ran out before it was seen ended"). The end finishes on
   the time read after a look's work, never the time the look began at. **Whether an end is over is decided on what is read after a moment's
   signals**, never before them: a process a moment's new scan found and that lived
   through its signal keeps the end open.
6. **What is signalled at each of the two moments, marker readable or not** (the user's
   decision 93, the former OPEN 8; decision 154):
   - the leader, while it has not exited: the sidecar's own child, held;
   - every process of the snapshot, or found by a new scan at a later moment while the
     harness is held, that is tied **by its parent or by the session** (the group's members
     are among them; the same admission at the scan and at the rescan), after its pid and
     start time are read again and
     are the same, and for the session its session: the tie was read while the harness
     lived and is a fact of the kernel, so no environment is asked of it (on macOS most of
     them can show none: the tool shell and any system program under it have their
     environment withheld);
   - every process nothing structural ties that a complete read shows to carry **this
     start's marker**, in the snapshot or found by a new scan
     at each of the two moments, after pid, start time, account and that marker's value
     are read again by the same standard.

   **Never the sidecar itself** (rule A, item 2): it carries this start's marker (2.2) and must
   live to write step 8. The leader is in the set by its hold, not by its marker. A
   process tied in several ways is one entry and is signalled once. The machine service and what
   stands under it (step 3) are never signalled, in the harness's group or out of it, and
   a marker scan at a later moment leaves them out by the same rule.
7. The outcome, at the last exit or at `T_close`, three lists (runtime.md section 5):
   `ended`; `alive`: a process of step 6 that is still there at the deadline as the same
   process, however it was tied; `unverifiable`: one that could not be checked again
   before a signal (its start time, or the marker it was found by, can no longer be
   read, or no longer matches while the pid lives) and so was not signalled. A process
   listed with no readable marker has an empty `marker` in the list. The page shows
   `alive` and `unverifiable` on the closed agent with pid, start and the command's
   name. The user's sweep (6.4) checks a marker, so it can end only those of them that
   carry one; the others are the user's to end by hand. What 6.0 leaves `unverifiable`
   without a look at a marker (no pid descriptor on Linux) is listed the same way.
   **Beside the three lists the outcome has `incomplete`**: the names of what the close
   needed and could not read (6.0, rule A item 4); empty for a close that looked
   everywhere. This is what is left of a case
   that was the ordinary one before decision 93.

   **What no close reaches or lists**, and the page says so in one plain sentence on the
   machine's process list ("anything else an agent left running can be ended by hand or
   by restarting the machine"; decision 97, which also turned down listing "possibly this
   agent's" processes by their working directory): a process that an *earlier* command left behind (its shell has exited:
   `nohup … &`, a double fork) whose environment is withheld or was cleared. Its parent
   is 1, its session is that shell's and not the harness's, and no marker is read. (The
   exit probe's one survivor was of this sort: a job in a session of its own, its parent
   1 once its command had returned.) One whose environment a complete read shows is found
   by its marker, as before. Finding the others
   would take watching every shell the harness starts, for as long as it runs: a process
   supervisor, which this is not. The same holds for a process without a readable marker
   that the harness starts in the moment between the snapshot and its own exit.
   The snapshot takes no process of another account (for example, a command run with
   sudo) and signals none; the parent chain follows the descendants of this account below
   one through its row (6.0, A2).
8. `closed` with the outcome: the close's entry ended `effect` and stated, the `closed` event, the notice; then it
   exits. A close with something `alive` has still taken effect when the harness is gone:
   the list is in `agent.close_outcome` and on the page, and the user sweeps it.

**Every close takes this one path, whatever became of the harness.** One that was never
started, and one that exited and was reaped before the close (2.8), differ only in what
step 3 finds: nothing for the first; for the second the marker alone, and steps 6
and 7 run on them. Steps 4 and 5 have nothing to ask or to wait for then.

#### 6.1.1 Steps 3–8 on a slow process table

**What stands.** [Decisions 87 and 93](README.md) (2026-12-01), in the user's
words and the record's words:

- 87, «一定要按时间来定吗？» — “Time limits, first version: events first.”
  The record calls for “a short forced end at a close, a few seconds.”
  The 5 s is this version's choice (14.5).
- 93, «不正常退出按进程树我能理解» and «进程树可以» — “At a close the harness is first
  asked to exit the normal way; what is still there and is tied to the agent by
  the process tree read while the harness lived, or by its session, is ended,
  marker readable or not, each after its pid and start time are checked again.”
- Rule A (6.0): “Ownership is proved, never matched.” “A group is a way to find
  processes, never a thing to signal.” The user on this fix:
  «修的时候提醒修根本原因 不要打补丁式修改».

**What happened before.** The host waited for the snapshot before it closed the
input. It waited for another listing before each signal, even for the child it
held. In a test with just the harness and its child, both ignored TERM. Holding
the third listing past 5 s prevented both KILLs. The core wrote `closed` with
both `unverifiable` while both ran. With the same listing returned at once, both
were gone at 3.01 s. The user confirmed this design for building on 2026-12-14
(«这份设计可以开始实现-》 开始实现吧»); what follows is as built, and what is not
built is marked so.

**The user, 2026-12-14, on what the page shows** — «ui变化可以».
While the close is owed and the machine sees the harness still running after
the sidecar is gone, the agent is `lost` and the page says “closing: it cannot
complete: its harness process is still running”.
It becomes `closed` when the machine has established the harness is gone and
the close has its receipt.

> **Built.** Decisions 87 and 93, rule A, the one loop, the one send and the
> one 5 s deadline are kept, including for a close that joins an end under way.
>
> **Built.** The held leader counts from the start: the entries already proved
> are kept, and the snapshot is taken before the harness is asked to exit in its
> own way, looking for processes for at most the first 0.5 s from the close
> (`FIRST_LOOK`, 14.5). A snapshot whose listing fails or runs out keeps the held
> leader under the boot it read, so a later moment lists again.
>
> **Built, by the manager's decision of 2026-12-13 on the two reviews of this fix.** The first look keeps its 0.5 s: the read of the machine
> service's identity in it is bounded by the earlier of that look's bound and its
> share of what remains of the close (a quarter), computed once, at the moment the
> read is asked (`set::cutoff`). Cut by the look's bound, the
> service is not named yet: no row is judged against it, nothing is made
> `unverifiable` for that, and the next scan that lists names it. A failed
> listing builds the leader's set under the boot that same read gave, without
> reading the boot again.
>
> **Built, by the manager's decision of 2026-12-13 on the two reviews of this fix.** What a set knows of the machine service is one value: not
> named yet (no listing has named it), read but not named (why), or named. A
> send says the one that holds ("no listing has named the daemon yet" for the
> held leader alone), never that the service differs from a read that named
> none. A join keeps the identity its own read named unless the later read named
> another, which then names none.
>
> **Built, by the manager's decision of 2026-12-13 on the two reviews of this fix.** The held leader is one entry whether its start was read or
> not: while it is held its pid is the child's, so a listing's row of it
> completes that entry (and a join matches the two reads' held entries by it);
> it gets each signal once. Once reaped or lost, an identity is compared whole.
> An entry made from the hold alone, its start not read, is marked a placeholder:
> an identity read whole completes it, and it never replaces one, so a joining
> close whose own listing failed leaves the start the earlier read gave (the
> re-check of 2026-12-13). The row a send reads of the held child under its
> lock completes it too, with no second read, so a table that can never be
> listed still gives the receipt the start that send proved; one no row ever
> completed is listed with its start empty, not known, never 0 (the third check
> of 2026-12-14). A scan and a join find entries by one index of them.
>
> **Built.** When the snapshot ends or its time is up, the harness is given its
> `leave` and its input is closed before the first signal (unchanged).
>
> **Built.** TERM is due at the leader's exit or 1 s from the close, whichever
> comes first; KILL 2 s from the look that gives TERM, at the latest one look
> (50 ms) before the deadline (unchanged).
>
> **Built.** With no leader to wait for, TERM is due at once (unchanged).
>
> **Built.** What is due is given at the first look at or after its time, in
> order, while time remains. When one late look finds TERM and KILL both due,
> each process has the two in turn, the held leader first, so no batch of TERMs
> comes before the leader's KILL (the re-check of 2026-12-13).
>
> **Built.** At each moment the open entries already held are signalled first,
> the leader first, by the one send; then the table is listed for new ones and
> they are given that same signal (`ending::give`). What each identity has had
> is kept, so it gets each signal at most once.
>
> **Built, by the manager's decision of 2026-12-13 on the two reviews of this fix.** The sends to what a scan newly found and the checks of what
> is still alive yield at one point: before each process, the next signal's due
> time is checked, and once it is due control returns to the moment, so that the
> held leader and the members already known get KILL first. What was not reached
> keeps its place for the KILL and for the final receipt. The one send and the
> 5 s stay.
>
> **Built.** Every send keeps step 6's proofs and A2 and A3, including a fresh
> read of the machine service's identity and the checks of the process and its
> tie, with the child's lock held against reap (unchanged).
>
> **Built.** A scan has a nearer bound than the deadline: the TERM's scan looks
> until a look (50 ms) before KILL is due, the KILL's until a look before the
> last look (4.90 s for a full end), so that what it read is checked and what it
> added is signalled inside the interval (`Ending::scan_until`).
>
> **Built.** The nearer bound is checked before each call and each row: past it
> nothing more is read and the due signal is given; the end's own deadline stays
> for the entries already held and for the last look.
>
> **Built, by the manager's decision of 2026-12-13 on the two reviews of this fix.** A proof cut by a look's bound while the close's own deadline
> has not passed leaves its row unread: counted in that step's note of what was
> not looked at, no entry made, so that the next moment reads it again. Only the
> close's deadline makes an entry lastingly `unverifiable`.
>
> **Built.** Each scan has A2's one whole listing, with the parent links through
> other accounts; the held leader and earlier proofs are kept when that listing
> fails or runs out of time.
>
> **Built.** On macOS a scan takes pid, parent, start and account, and of this
> account's processes group and exit state, straight from `KERN_PROC_ALL`
> (`Table::listing`), without reading each process first.
>
> **Built, by the manager's decision of 2026-12-13 on the two reviews of this fix.** A scan's listing is one method of the table, which says
> whether it gave the whole table or this account's rows: one attempt at the
> whole table a scan; where the system refuses it, this account's rows are read
> one by one at once, never the whole table asked again.
>
> **Built.** That listing (`Brief`) is kept apart from 14.1.2's full rows: it has
> no session, so a session still to be read can never be taken for one the
> system gave.
>
> **Built.** On Linux the listing reads each pid's record (the directory gives
> only numbers), and so does macOS where the whole table is refused; there is
> no Linux fast path.
>
> **A stated limit, written by the manager's decision of 2026-12-13 on the two reviews of this fix (the security review's text).**
> On that row-by-row path a listing that does not finish inside a look's bound
> gives nothing, so the first look keeps the held leader alone. With what is
> held signalled first, the leader may exit at TERM before any listing finishes;
> its descendants then lose the tree tie, and those outside its session that
> show no marker are found by nothing. For a listing that takes between 0.5 s
> and about 1 s this is worse than before this fix (the snapshot had the close's
> whole time then, and found them); for a slower listing it is better (the
> leader is ended), for a faster one the same.
>
> **Measured by the manager on Linux, 2026-12-14** (accept-ec2.md 10.1).
> All samples came from one run on one c7g.xlarge (4 cores). Each sample
> timed one row-by-row listing. The manager calculated p95 by nearest rank.
> Each row below gives 30 samples. Own rows are processes of the build account.
>
> | Processes | Own rows | Busy loops | Median (ms) | p95 (ms) | Max (ms) |
> |---:|---:|---:|---:|---:|---:|
> | 500 | 325 | 0 | 5.3 | 5.7 | 6.8 |
> | 500 | 325 | 20 | 30.0 | 36.0 | 41.9 |
> | 5000 | 4825 | 0 | 60.2 | 60.6 | 70.7 |
> | 5000 | 4825 | 20 | 321.0 | 338.1 | 349.7 |
>
> None of the 120 listings reached the first look's 500 ms bound. The whole
> look, tables of more than 5000 processes, machines with fewer cores,
> other machine types (including x86) and repeated runs were not measured.
>
> **Built.** The listing is indexed by pid and by parent and walked down from
> the held leader in memory, so a child in the last row comes before the first
> unrelated process.
>
> **Built.** The walk only chooses whom to check first: A2 is applied to the
> listing, the candidate's own row is read whole with the same start and account,
> and each link is proved under the child's lock as A1 asks before a tree tie is
> taken.
>
> **Built, by the manager's decision of 2026-12-13 on the two reviews of this fix.** A candidate whose own row, read again for its link, shows
> another account is final for that scan: no tie takes it and nothing is sent
> to it. One whose pid, read again, names another process or none is gone for
> that scan: nothing more is read of what has its pid now, its marker included.
> The listing is indexed once, by identity for what the set already holds; the
> tree is taken from the rows still to read, and the rest split once, in the
> listing's order, into the leader's group and the remaining rows.
>
> **Built.** For A2 the walk to the machine service starts at the candidate's
> row in that listing, whatever a later read shows of its parent.
>
> **Built.** A parent gone before the check gives no tree proof, a link that
> cannot be checked stays unknown, and a link proved before the parent exited
> stands.
>
> **Built.** The leader's group is checked next. At a signal moment what each
> step proved is given its signal before the next step reads further: the tree,
> then the group, then the remaining rows for session members.
>
> **Built.** The lock is taken for every use of the held pid in a step and given
> up before the one send, which takes it itself (A3).
>
> **Built.** A group can point to a session member but misses other groups in
> that session, so the remaining eligible processes are read while time remains:
> on macOS a row is `getsid` between two records of the same start.
>
> **Built, by the manager's decision of 2026-12-13 on the two reviews of this fix.** A look reads only the rows it can use: the remaining rows are
> read only when it asks for a session, has a recorded command's session or
> searches for a marker. A death's look (2.8) asks none of them and reads none:
> its group's members get their signal without the account's other rows read
> first.
>
> **Built, in this form.** Each tie is taken from what was read whole of that
> process in the step that read it: its proved tree link, its session, its
> group, a recorded command's live session; never from the listing alone. A
> session a send relies on is checked again at the send. Markers are searched
> last, among processes no structural tie took, and only those whose row was
> read (A4).
>
> **Built.** Entries a later step proves get the signal of this moment while
> time remains, still once per identity and signal.
>
> **Built.** `incomplete` says apart a listing that failed or was not finished,
> processes under the harness left unread, processes not looked at and processes
> not looked at for a marker, with counts.
>
> **Built, a stated limit.** Step 7's lists name identified processes only: a
> process can survive unseen if its parent exits before the link is proved, it
> appears after the last scan, the listing or remaining searches run out of
> time, or it leaves the tree and session and loses its marker.
>
> **Built.** A join keeps the earlier deadline and signals; a failed start runs
> the same order (TERM due at once), its deadline counted from before its
> snapshot and its first look at the time after it, so the snapshot takes
> nothing of the 2 s between TERM and KILL, and a look that comes that late
> finds both due and gives them in turn; each of its looks decides its finish
> and its wait on the time after its work, never the time the look began at.
> The host's end and a failed start's give a look's signals and read what is
> gone by one call (`Ending::act`). A death is left to 2.8's group rule.
>
> **Built.** `closed` with the close `effect`, or `stopped` at a failed start, is
> reported only when no leader was started or its exit or reap is known, by the
> child's state, even if other processes remain.
>
> **Built, by the manager's decision of 2026-12-13 on the two reviews of this fix.** "Known gone" is one predicate, taken from the child's hold
> the host keeps for this start (exited or reaped), for a close's end and a
> failed start's alike; a start that failed after its harness was started keeps
> that hold too.
>
> **Built.** Without that proof (a failed wait gives none), the sidecar writes a
> warning with the lists and gaps ("the harness's exit was not confirmed"),
> leaves any close begun and exits without either final notice.
>
> **Built, by the manager's decision of 2026-12-13 on the two reviews of this fix (the code review's simplification, chosen by the implementer
> as the decision allowed).** That outcome is final for the start: the warning
> is committed and the sidecar exits at once, with no second round in which a
> later input could still say `closed` or `stopped`. Nothing is lost by not
> waiting for the connection to take the rows: the page reads the output file
> itself, the warning changes no agent state at the machine service, and the
> service settles the agent by its own path (the sidecar gone, the row `lost`,
> 6.5's end of the recorded harness, the marker sweep's receipt). The host's
> last step, the connection's close, waits only within what is left of the
> shutdown's one deadline, and a failed start's end gives the shutdown that
> deadline: an end whose harness is not known gone ran to it (a failed start's
> always; a close's unless the harness's wait failed before), so nothing waits
> after it.
>
> **Built (nothing of the service changed).** 2.6 and 6.5 take their usual
> course, with the lock free and the recorded harness proved before any signal;
> on `Dead` the existing marker sweep for an outstanding close gives its own
> receipt and settles it once ([delivery.md](delivery.md) R8).
>
> **Built, not tested on its own.** With a signal alone and no recorded close, a
> death confirmed later is left to the usual `stopped` and recovery rules (no R8).

### 6.2 The marker

`WORKRIVER_AGENT=<agent id>/<generation>/<tag>` **[one-way]** (a process outlives an
upgrade, and the list must still read its marker). `tag` is **the data directory's own**:
12 hexadecimal digits, random, made once by whatever first holds `<data>/lock` (the machine service,
or the development build's `claim` and `seed`) and kept in `<data>/tag`, read from there
at every later start. Never a constant, and never of anything two directories can share:
not of `machine_id`, which two seeds of one seed give alike. So two data directories on
one computer, the same agent and start number in both, never take each other's processes by
the marker. **A stated limit**: a copy of a data directory carries its tag.
Any two directories made to carry the same tag in that file are one to the marker.

| System | Environment | Start time |
|---|---|---|
| macOS | `sysctl` `KERN_PROCARGS2`, parsed past the arguments (where they begin by the path's alignment to the process's pointer size); a value only from a record that holds the environment's end (6.0, A4). **A record cut after its arguments shows nothing, not "no marker"** (the system withholds its own binaries' environment: N0, `/bin/sleep`, `/bin/sh`; measured on macOS 26 to be that cut) | `proc_pidinfo` |
| Linux | `/proc/<pid>/environ`: a value only from a read that is not empty and ends where its last variable does (A4). A refusal and an empty read show nothing | `/proc/<pid>/stat`: a time since the boot, which is why an identity that is written down carries the boot (2.4) |

A start time is kept and compared whole, in the unit of 4.3, never rounded to a second:
two processes that started within one second are two.

Only the marker's value is ever taken from an environment; nothing else of it is kept,
logged or shown. A process that clears its environment is not found: the stated limit.
Each call is checked one by one in slice N2.3, on both systems.

Measured for Codex on macOS: the marker is read back from a child of the tool shell; the
tool shell's own environment is withheld; **an MCP server Codex starts does not get the
harness's environment and so has no marker** unless its configuration forwards one.

**The adapter forwards the marker to no MCP server of Codex's configuration, and reads
none of that configuration** (the user's decision of 2026-12-08). Measured in N2.0 and
by the use cases (M7, 0.174.0): a stdio server whose configuration at the thread's start
forwards the variable has it, by its own report and by the kernel's read, and one that is
not forwarded has none; the adapter uses neither. **The limit, stated**: an MCP server
Codex starts is tied by its parent and by the session at a close (6.1), and **an MCP
server that outlives a harness that died is in no list of leftovers**: no marker finds it.

**workriver's own marker is the only one** (the user's decision of 2026-12-06,
«去掉», which replaces decision 96). No variable of a harness's own is read to find a
process: what carries no marker of ours is found by its tie to the harness while the
harness lives (6.0), or, the harness a dead sidecar left, by the `harness.json` record
(6.3, 6.5); after that it is not found.

### 6.3 Processes and leftovers, as the machine page reads them

One read of `agents`, made when asked, never polled: every process of this account whose
marker has this directory's tag, as (pid, start, marker), with its command's name, grouped:

| Group | Is |
|---|---|
| An agent's processes | The marker names an agent's present start, not known dead and its close not accounted for |
| **Leftovers** | The marker names an agent that is not there, a start its row has left, or a start that is `stopped` or whose close is accounted for |

**An entry holds what a sweep will need of it**: pid, start time and boot; **how it was
found, one field with two forms**: a marker that was read, as `name=value`, or the record
its maker wrote (`harness.json`, for the harness a dead sidecar left; it may show no
marker at all, and none is made up for it); its agent; and
**the fence**: the number `launch.json` gave at the read (6.0, B5). **These are one
fact**: the fence is read, then the agent's row, the lock's file and the table, then the
row and the fence again, and if either changed the read is made again, so no entry pairs
what one start showed with the fence of the next. A sweep carries
its entries whole, through the order and into the action's record (inputs.md 2.4), and
ends each by how it was found and what the machine shows when it runs (6.4). **As what an
entry is listed** (a process of the present start; a leftover by our marker;
the harness its sidecar left) is the page's grouping, and
is not in the entry. An entry without these (an order written before this rule) is `unverifiable`; "these" is by
the form: one found by its maker's record is whole without a marker, and is checked
again by that record (6.5's evidence) where another is checked by its marker. **The machine service is
never in the list**: it is named (2.1) and dropped. A sidecar is in it, by its marker, so
that the user can end one that hangs (2.6). **An entry is marked "the sidecar" at the
list's read, and only when two things agree there**: the lock's file names that
identity (2.3), and that process holds a descriptor of the lock's file (6.0, B1). At
most one entry of an agent is so marked.
**The harness a dead sidecar recorded is an entry too, whatever its environment shows**:
with the lock free and `harness.json` naming a live process of the start
`launch.json` names (6.5's own evidence), it is listed as "the harness its sidecar
left", so that the force-end the page offers in 2.6's case 2 has it to name.

**What no marker shows comes from the last outcome, not from this read**: the
`unverifiable` of a close or a sweep and its `incomplete` are kept in `agent.close_outcome` and in the sweep's
record. The agent's line gives the process count and names what this start's
close could not check (`incomplete`), even when both `alive` and `unverifiable`
are empty ([page.md](page.md) 5.3).

### 6.4 A sweep, as an event flow

```mermaid
sequenceDiagram
  participant U as the user
  participant I as inputs (X5)
  participant C as the consumer
  participant W as the sweep (a thread of the runtime)
  U->>I: a sweep, the list as shown
  I->>I: the sweep's row, accepted
  C->>W: Runtime::sweep(action, Processes(list)), whenever the receipt is owed, one execution per action id
  W->>W: machine.sqlite, accepted (the list as asked), then possibly_issued with the outcome if it is never heard of again
  W->>W: each process, by its entry's need, check again, TERM, 2 s, check again, KILL, 3 s
  W->>W: machine.sqlite: done, per process ended / alive / unverifiable
  W-->>C: Swept (through the queue)
  C->>I: the receipt confirmed, with the detail
```

- **Every sweep is an execution of rule B** (6.0): one at a time per agent, one per action
  id, its mark written once before its first signal with the outcome it has if it is never
  heard of again, one `Swept` whatever happened. One worker ever passes that mark (B4).
  A user's sweep that names processes of several agents is carried out agent by agent,
  each one's lock let go before the next is taken.
- **"Check again"** before each signal is rule A's items 1 to 3: pid, start time and
  boot; the account; what of its own it was listed by (its marker by a complete read, its
  session); not the machine service, which is the one the list's read named.
  A process that is gone is `ended`; one that no longer matches or cannot be read is
  `unverifiable` and not signalled.
- **The path of an entry of the user's sweep is chosen at the act** (rule A), by how it
  was found and what the machine shows when the sweep runs, never by how it was listed,
  and never waiting for the lock (item 6's wait is for what nobody asks again: the sweep
  before a spawn, a dead start's close; the user reads the list again):

  | Found by | What the machine shows when the sweep runs | The path |
  |---|---|---|
  | Our exact marker of start m | `launch.json` names another start than m | The marker read again, and nothing more (6.0, B2): no lock and no fence. A start since it was listed changes nothing for it, since its marker names a start that cannot run again; so it has one answer, listed before a later start or after |
  | All else: our exact marker of the start `launch.json` names, the record its maker wrote | `launch.json` names another number than the fence the entry carries | `superseded` at once, without the lock: a fence only grows, so refusing needs no lock; acting does. An entry listed while its fence could not be read, the fence read now, is refused for that, at once, never `superseded`: a failed read is no answer (rule A item 4); one that cannot be read now either goes to the lock, and is refused as the fence that cannot be read |
  | The same | The fence is the entry's; the lock, tried once, is taken | Each checked again under the lock (the record: `harness.json` still names it, of that start) and ended |
  | The same | The fence is the entry's; the lock is held | Its sidecar is the hand: the sequence below, only when the order names the sidecar (the entry the list marked as it) and it agrees now. Otherwise nothing is sent: `unverifiable`, "sidecar not identified" (step 2), with "its sidecar holds the agent" when the order names none |

- **Ending a start that does not answer is one sequence, and at each step one hand.**
  1. The lock is tried, once. **Free** (6.0, B1): the machine service holds it and
     is the hand; step 4.
  2. **Held: the sidecar is the hand, and the machine service's whole part is one signal to it.**
     **"The sidecar" is believed only when three things agree** (2.3; 6.0, rule A item 1
     and B1), compared field by field before each of the two signals to it: **the entry
     the list marked as the sidecar** (6.3; not any entry that happens to match); **the
     identity in the lock's file**, read now (pid, start, boot, and the start number, which
     must be the one `launch.json` names and the entries' fence); and **that process
     holding a descriptor of the lock's file**, read now. Then TERM to it, which is a close
     by hand (2.5): the sidecar ends its harness and everything its launch ties, writes
     `closed`, and exits, within `T_close`. The machine service signals nothing else meanwhile.
     **No marked entry, no record, a read that failed, or any disagreement: "sidecar not
     identified".** Nothing is signalled
     as the sidecar, and no other process that shows the same marker is taken in its
     place; every entry is `unverifiable` with that reason and stays in the list, and
     the page says that these are for the user to end by hand, one by one.
  3. If the lock is still held 1 s after `T_close`: the record is read again and, as
     before, KILL to the sidecar, which cannot
     then act as the hand; the lock comes free with it. Still held 3 s later: the
     entries not yet settled are `unverifiable` ("its sidecar still holds the agent").
     **The lock can come free before the sidecar exits.** Once the machine service
     holds it, step 4 checks the sidecar's listed fence along with the other entries.
     An unreadable fence or a different start number means no further signal and the
     same refusal as for the other entries. When the fence agrees, the sidecar's
     entry keeps the signals already sent to it.
  4. **With the lock, the fence is read, then each entry left is checked again**: gone,
     `ended` (the sidecar's own close ended it); otherwise TERM, 2 s, KILL, 3 s.

  **What naming the sidecar asks for is the close, not a sweep of a list.** The page
  offers this only beside a close of that agent that is accepted (decision 95), and it
  is that close which gives the right to end the whole start: what the sidecar ends
  on TERM (6.1, a process started after the list was read among it), and what the
  machine service's sweep of the dead start ends if the sidecar had to be killed, are that
  close's effects and are in the close's outcome. The sweep's own record and receipt hold
  only what the machine service itself sent under it: the signal to the sidecar and step 4's
  named entries, never more than the list. So the scope is the same whether the sidecar
  answers or not.

  There is one durable close outcome either way: the sidecar's `closed` row if it wrote
  one; otherwise the start is dead and its close is carried out by the machine service as
  any dead start's (runtime.md 12.2), after this execution, in the agent's turn.
  **Where the system cannot signal safely** (Linux with no pid descriptor) step 4 sends
  nothing, and the receipt says so with each pid: "end it by hand". The agent is free
  when that process is gone, by whatever hand: the next look answers `Dead` (2.6).
- A sweep asked again (the machine service restarted with the receipt in progress, or the consumer
  started again): a record that is `done` is returned as it is; one that runs is left to
  end; one cut short (`possibly_issued`, no worker of it running) sends nothing and is
  `done` with the outcome written beside its mark (6.0, B4): every entry it was about to
  signal `unverifiable`, "interrupted: it may have been signalled", and `incomplete`,
  "interrupted: workriver stopped during this sweep; what it was about to signal is not
  confirmed ended: read the list again". The receipt says that much; the machine service's log says
  the same when it ends such a record. The user reads the list again and sweeps what is
  still there under a new id.
- **The marker sweep of a dead start's close** is the same execution and record, with
  `Marker {agent, generation}` in place of a list and the close's action id. It ends
  what carries that exact marker, and nothing else (6.0, rule A item 4). So what a dead start
  left is found by workriver's marker, or by the `harness.json` record (6.3, 6.5). **Whether there is anything to look by
  is asked of the launch's record first** (6.0, rule A item 4): not marked, nothing ran
  and nothing is looked for. This sweep has no harness session and no parent to tie a
  process to (decision 93): a process with no marker readable that outlived a harness
  which died with no close (an MCP server, a command's shell and what stayed in its
  session) is neither ended nor listed.
- **The sweep before a spawn** (decisions 94, 144; section 9) is the same again, under an
  action id of its own, `launch:<agent id>/<generation>`, the start being the one to
  be started (kept in `machine.sqlite` only; no sidecar reads one). Its record is also
  where the launch's deadline is kept (2.7). **It names every start of the agent
  below the new one**, whether it died or was closed: for each, what the marker sweep
  above takes. A start that never ran costs nothing. It holds the lock from its
  first read, and the runtime keeps the lock after it for the spawn (6.0, B3), so
  nothing of the new start exists while it runs and nothing happens between its end and
  the spawn. **A `Swept` of it that arrives for a start the row has left, or whose
  launch has failed, starts no spawn** (2.7); the runtime lets the lock go when it is
  told so (`kill`, section 12).
- The waits are the forced end of 6.1, and end early in the same way.
- A TERM that reaches a living sidecar makes it close its harness (2.5).
- **What the user's sweep of an agent that does not answer leaves** (the user's decision
  95, the former OPEN 10: «死掉的时候显示个重启按钮不就行了»). Without a rule the same button
  would have two ends: a sidecar that can still act on TERM closes by hand and the row is
  `closed` (by workriver, 2.5); one that cannot is killed, the row is `stopped`, and a
  manager or a teamlead is started again by X10. One end: **it stays ended, and its line
  shows a start button; it is not treated as a crash and is not started again by
  itself.** The page
  offers "end its processes" on a present start only beside a close of that agent
  that is accepted and cannot complete (2.6), so the close's row is there whichever way the
  sidecar goes, the row ends `closed`, and recovery leaves it alone (runtime.md 7). A row
  `starting` is no exception: its close is accepted too (decision 86). This is for the
  user's own force-end only: **a manager or a teamlead that really crashed is recovered**
  by X10, by its waits and its limit (runtime.md 7). An agent of any kind can be ended this way; a worker is never
  started again by workriver in either case, and after a force-end by nobody: it is
  closed, and `agent resume` takes only a worker `stopped` with no close accepted
  (permissions.md T17). Its teamlead can start another worker for the task.

### 6.5 What the machine service ends by itself (decision 88)

The user's rule stands: ending a leftover process is the user's. The one exception the
user decided is **the harness our own sidecar recorded, when that sidecar can no longer act
for the agent** (2.6, case 2). Both rules hold it as they hold everything else. The tie is rule
A's first: `harness.json` is the maker's own record of the process it made, written
under the agent's lock with the start number and the boot. The hand is rule B's: the
look takes the agent's lock, without a wait, and holds it through any signal. A free
lock proves that no sidecar can still act for that agent (6.0, B1). Its process may
still be exiting. The fence is that `harness.json` names the start number `launch.json`
names.
Only `harness.json` names the harness left behind, with no independent check of who started it.

1. When the lock is taken and `harness.json` names this start and a live process
   (pid, start time, boot), the runtime keeps the first observation time in memory per
   (agent, start number, pid, start time). This
   gives the harness time to exit after its pipes close. At the first observation at
   least 1 s later, the identity is read again (rule A, item 3) and TERM is sent; the
   send time is kept with the first observation time.
2. At the first observation at least 5 s after TERM, the runtime repeats the same checks
   before sending KILL to the surviving harness. Observations follow 2.6's backoff.
3. The answer is `NotKnown` until the process is gone, then `Dead`.

- **That one process and no other**: no signal to its group, no marker sweep. What else
  that start left is a leftover (6.3), or is ended by the marker sweep of its close
  (6.4).
- It is not a sweep and has no receipt or record: a signal to a process that is checked
  first can be sent again. After a restart of the machine service the first sighting
  starts the grace period again. Each signal is logged.
- **A record that does not prove, proves nothing**: an identity of another boot names a
  process that is gone (`Dead`); one that is not whole (no `boot`: no released version
  wrote such a file) or whose boot cannot be read now is `NotKnown` while a process has
  that pid; one that names the machine service is never signalled (rule A, item 2).
- **Where nothing may be sent** (not this account's; no pid descriptor on Linux), or the
  process is still there after the KILL: nothing more is tried, and the page keeps case
  2's line with the pid. The user's force-end (6.4) is the way out where a signal can be
  sent, and ending that process by hand where it cannot; either way the next look
  answers `Dead` once it is gone.
- **Never the sidecar** (decision 88): a sidecar that holds its lock, whether it answers
  or not, is ended by the user's sweep alone (2.6 case 1, 2.7), **but a sidecar of before
  a restart of the machine service, which that service ends at its start** (2.1;
  [services.md](services.md) 5.3).

## 7. Output: who writes, who reads

- **Writes**: the sidecar, and nothing else, ever.
- **Reads**: `workriver-sidecar`'s reader opens the file read-only (WAL lets it read while
  the sidecar writes) for the machine service, which sends the output to the data service
  ([services.md](services.md) 8.1). `agents`' "read output" reads it there, authorized as
  any read (a blind worker's scope included). Pages are bounded: by `seq` (after or before a
  position), by turn, by kind; at most 500 rows or 4 MiB a page; opening at the end reads
  from the end. **A read does not return `raw` unless it is asked for** (decision 98):
  the pages the conversation is drawn from select the mapped columns only, so their size
  and their bounds are what they were (a `delta` row may again hold several frames'
  text, decision 99), and `frame` rows are left out of them. **Every read also returns
  the `seq` it looked up to** (the last row it passed, shown or not; the file's head
  when it reached the end), and the next read goes on from there: a stretch of `frame`
  rows gives a page with no rows and a position that moved, and is passed once. `head`
  may therefore announce rows the page does not draw. For a read restricted to
  one start, the head and the end of the forward read come from that start alone
  in the same snapshot, including its frames (zero if empty). `raw` is
  asked for by a flag of the same read (one row by its `seq`, or a page), under the same
  authorization; its bytes as received then count toward the 4 MiB, however few they are
  kept in, and a row too large for a page is told by its sizes, its frame not unpacked. A
  frame that cannot be had from what is kept (4.1) makes that row unreadable to this read
  alone: the page's other rows are read. A frame read in parts is unpacked for each part. At
  the line reader's bound of 64 MiB that is 16 parts and 0.4 to 1.5 s in all; nothing in the
  product reads one so today. `raw` is never sent to the data
  service: it is a read the agent's machine answers, only while it can be reached
  ([services.md](services.md) 6.4, 8.2). The page offers it as "the harness's own frame"
  on a row, and shows it as text. `agent read` and the page use the same read.
- Live: the output's `head` notice says the file grew (one sent for the background may name
  no new `seq`, 3.3); the machine service sends the rows above
  that start's output position (file, generation and `seq`, independent of
  `agent_position` in 3.5). Earlier starts send their own remaining rows.
  The data service announces a later position on commit and the page reads after the
  last position it has ([services.md](services.md) 8.1; [perf.md](perf.md) item 14).
- An approval's whole request is its `request` event, read by `seq` at the data service,
  "not arrived yet" until it has come (services.md 8.1).
- **Size**: the machine page shows each file's size (with its `-wal`) and the total, and
  warns when the total is above 10 GiB. Nothing is deleted. What `raw` adds to a file is in
  4.1; streamed deltas add nothing (decision 99).

## 8. Idle reminders and quota, N2's part

### 8.1 Idle reminders

The table and its conditions are runtime.md section 6. N2 builds the timer:

- When a notice makes a row `idle`, the consumer sets that agent's deadline to the first
  threshold from `state_since`; when the first reminder is written, to the second. An idle
  agent whose `unusable_reason` its own `usable` clears counts from the clearing instead
  (runtime.md section 6).
- At the deadline the consumer runs X14 for that agent: one unit that reads the row, its
  tasks and its team again and writes the `reminder` row and its message, or nothing.
- After a restart of the data service every row is `lost` until its `hello`, so `state_since` and the
  idle period begin again then. A reminder can come up to one threshold late after a
  restart, and what was said is not said again.

### 8.2 When the harness cannot be used now

One rule for every error of a harness that means it cannot be used now, the quota used
up and an expired sign-in alike (the user's decision 177; [delivery.md](delivery.md)
section 5). Claude's evidence and lack of a read are in 5B.4. What is Codex's of it:

- **The adapter names the reason**, whether the error came as a turn's failure or as
  the reply to the write itself ([delivery.md](delivery.md) section 5). Codex's list has
  two (the user's «b», 2026-12-09):
  - `quota`, by the class alone (measured with a scripted 429: an `error` with
    `codexErrorInfo: usageLimitExceeded`, then the turn `failed`);
  - `sign_in`, **by the measured pair and by nothing less**: `codexErrorInfo:
    "unauthorized"` **and** the words "Your access token could not be refreshed because
    your refresh token has expired. Please log out and sign in again." (measured with an
    expired refresh token against a local stand-in of the sign-in service; the pair came
    at the `error` notification and at the turn's end). `unauthorized` with any other
    words (the measurement's control: an account that is not the one selected) is not on
    the list.

  Any other error is a failed turn, or a refused write, and nothing more. **The words are
  English text of 0.174.0**: when a later Codex words them differently the rule silently
  stops acting, and the message ends `no_output` once, as it would without the rule. One
  use case on the real binary per Codex version (decision 167) shows it at an update: an
  expired refresh token gives `Unusable {sign_in}`.
- **The sidecar notes it** and is not free while the note stands (4.4). The state goes on
  beside the note (4.5): `idle` after the failed turn, `working` in a try. It writes and
  reports `unusable {reason, text?}` first and `turn_ended` (`why: failed`) after it
  (3.3), and `hello` carries the reason while the note stands (`hello.unusable`). **What
  a `hello` states is what holds**: with the reason, the fact stays, so a restart of the
  data service or a lost connection neither clears it nor tells anyone twice; without
  it, the fact is emptied, so a new start, whose harness has failed at nothing yet,
  carries none of the start before (decision 182: the fact is its own sidecar's). An
  `Unusable` of another reason while the note stands: the note takes the later reason
  and `unusable` is stated again. What the data service records and whom it tells: runtime.md section 6.
- **The message whose turn failed so with no item of the model after it, or whose
  write was answered so, is to do again** (5.2). Measured: the echo comes before the
  usage error, and the failed prompt stays in the thread, so that each later write adds
  a copy before the model ([delivery.md](delivery.md) section 10). The adapter removes
  it by `thread/revert` (section 10), and the model is given the message once.
- **Asking**, at two moments only (4.4): the minute's timer, and the arrival of a
  message. When a message is to do and the note stands:

  | Reason | The adapter | |
  |---|---|---|
  | `quota` | Has a read: `account/rateLimits/read` | **Usable is one thing only**: `ordinaryUsageAllowed` is `true`. The schema says of that field: null means unavailable, and a client must not infer recovery from percentages or reset times. So `false`, null and a read that fails all leave the note; a window below 100 and a reset time that has passed prove nothing. Whether the read is itself limited at once a minute is not measured |
  | `sign_in` | Has no read known (measured: `account/read` gives an account whether or not the sign-in can be used) | The first to-do message is written: the model's first output ends the note; a failure of the same kind leaves it and the message to do, and nothing is written before the next minute. Each such try is a failed turn: about 480 failed turns and 960 statements over a night of eight hours (the user chose it, decision 177). The tries are records of the agent's file; the page's output does not show them (5.2) |

  A message that arrives (an entry made to do; not a delivery repeated in a `give`) is
  asked or tried at once. No reset time is
  kept, and nothing is asked while no message is to do. `account/rateLimits/updated`
  has no `ordinaryUsageAllowed` and decides nothing (measured in N2.0, signed in: none
  in 60 s of idleness before a live turn and none in 60 s after it, two during it).
- **When the note ends** the sidecar reports `usable` and goes on with its to-do
  messages by the ordinary order. workriver writes nothing of its own making to the
  agent, switches no model and starts no worker (decision 89).
- Not verified: a real subscription running out, and a real expired sign-in. Only the
  scripted stream and a local stand-in of the sign-in service were used.

## 9. Recovery, N2's part

- The process side of runtime.md section 7 is 5.1: resume, else a new thread.
- **A start above the first is told that it was restarted** (the user's decision
  90). The manager chose the first accepted `hello` outside a pause. At that
  point the machine has swept before spawning the sidecar. The harness need
  not be up. The data service writes the position at zero, the system message
  and its delivery to the agent in one unit, before the first `give`. A failed
  unit leaves all three unwritten. During a pause the binding alone is made
  for a waiting start. A reconnect after the pause uses the ordinary rule.
  A start without an accepted `hello` gets no message. If the launch fails
  after it, the message stays and the next start gets its own.

  The manager gets it in the project channel and the teamlead in the intent
  channel. A blind worker gets it in its review thread. For another worker
  take its first doing task by number, else its first assigned task still to do
  by number. Use that thread, or the intent channel if neither exists.
  The ordinary order (1000) puts an earlier user message before it and a
  waiting agent message after it. The manager chose one text for a resumed
  session and a new one alike.

  > You were restarted: run `workriver brief`. workriver tried to end what your previous start left running: check what is still running and start again what you need.

  The message is a prompt like any other. Its session is resumed at the next
  start once a prompt result proves input (5.1).

  The message does not say more than the sweep did: it may have left processes `alive`
  or `unverifiable`, and some are out of its reach (below), so a port or a file may
  still be held.

- **What the start before left of its deliveries** is said by the new start when it opens
  the agent's file: what was begun is `unknown`, a to-do stop or answer is `not_done`, and
  the to-do messages go on ([delivery.md](delivery.md) R7, section 5).
- **A worker ended by its machine service's restart is started again**: its new start is
  claimed in the unit that records those deaths, as far as X10's conditions allow
  ([services.md](services.md) 5.3); a manager and a teamlead are started by their rules.
  A worker that died by itself is not recovered by
  workriver (its teamlead resumes it). Either way its new start is one above the first
  like any other: the sweep below and the message above are the same for it.
- **A restart of the machine service rests on section 1, item 1 and on the sweep before
  every spawn** ([services.md](services.md) 5.3): each sidecar of before is sent KILL and
  its harness goes with it, and what the harness started in sessions of its own is ended
  by the sweep before the next start's spawn.
- **Processes the dead start left are ended before the new one starts** (the user's
  decision 94, the former OPEN 9; the user's reason: the restarted agent is told so, and
  can start again what it needs). `dead` asks only that the sidecar and the harness are
  gone. A tool's process can outlive both (measured: a foreground tool process was alive
  2 s after its app-server was killed, in its own group), so a build, a script that edits
  files or a server on a port may still run in the worktree when the next start begins.
  - **Before every spawn of an agent, what its earlier starts left is swept** (the
    user's decision 144): one rule for a recovery, a worker's resume and the user's own
    start after a close; how the start before ended, by a death or by a recorded
    close, makes no difference. **Under X25, the data service
    sends one start order after approval.** The machine service sweeps each earlier
    start's marker (6.4) and spawns the sidecar under the same lock. **A
    first start has the same sweep**. It names nothing and ends at once, and with
    it the first spawn has the lock and the deadline as every other has. **The machine sets the deadline
    when it accepts the order** (2.7), so a sweep that never reports cannot leave the row `starting` for
    ever, nor a close accepted meanwhile (decision 86) unsettled. Until the spawn is
    made the start is observed `NotStarted` (2.2, 2.6), so nothing claims the next
    one over it, and a consumer that started again sends the same order with the same tokens. **A sidecar
    of the start before that has said `stopped` and not yet exited holds the lock**:
    the sweep is put aside until it goes (6.0, B6) and is not counted as done. **Only the
    deadline can end a pending launch (O2). A close goes in the first `give`.** The sweep's own end is the forced end of a
    close.
  - It is the crash's sweep (6.4). **What no marker finds is out of reach**, as 6.1 says of an earlier command's leftovers; the
    page's sentence for it is 6.3's.
  - What it could not end (`alive`, `unverifiable`) does not hold the spawn back: those
    are leftovers (6.3), the agent's line says how many, the restart message says that
    not everything could be ended (above), and the user closes them. **Nor does a sweep
    that had its right and could not look by everything** (`incomplete`, 6.0, rule A item 4):
    it is not asked again. The agent's line omits the reasons for an incomplete
    sweep before a start. The stored outcome can still be an earlier close's,
    since an empty sweep leaves it unchanged ([page.md](page.md) 5.3).
    **A sweep that `failed` is the other case and holds the spawn** (6.0, rule A
    item 4): it could not read the table, the boot or the fence, or write its record, so
    it has shown nothing; it is asked again after the pause, and the launch's deadline
    ends the waiting.
  - When the machine service stops after accepting the order and before the spawn, the row is
    found `starting` with nothing spawned and the next start is claimed (2.7). That
    one's sweep names the start that never ran **and, behind it, the one that really
    died**: it names every start below the new one (6.4). So decisions 94 and 144 hold in
    this corner too, and the restart message says no more than what was done.

## 10. What N3 (the Claude adapter) gets, and must not have to change

The adapter interface, inside `workriver-sidecar` (names **[two-way]**):

```rust
pub trait Adapter {
    /// The program, its arguments and the variables to remove. No secret and no MCP
    /// configuration in the arguments.
    fn command(&self, launch: &Launch) -> Command;
    /// The first writes of a session. "Up" comes back as a fact.
    fn begin(&mut self, out: &mut Out);
    /// `guide`: put before the text, in the harness's own way, when the core asks for it
    /// (the session holds another guide than this binary's, 5.1).
    fn prompt(&mut self, entry: &str, text: &str, guide: Option<&Guide>, out: &mut Out);
    /// End what is under way in the running span, in the harness's own way. Called only
    /// for a harness turn the harness named (`span.harness_turn` is set), and it always
    /// writes.
    fn stop(&mut self, span: &Span, out: &mut Out);
    /// Asked before the core begins the answer: no write is `not_done`, `cannot_read`,
    /// never begun. `request` names the request by `instance`; its `id` is the harness's
    /// own, what the reply is addressed with. An adapter writes nothing when a reply of
    /// that id cannot name one call (`Requests::reply`, 14.1.3). Returns whether a reply
    /// to the write is to come (14.1.3).
    fn answer(&mut self, request: &HarnessRequest, payload: &Value, out: &mut Out) -> bool;
    /// Ask the harness to exit in its own way (6.1 step 4): called by the core when it
    /// reads a close; its bytes go with the effect that ends the harness and the host
    /// writes them as "`leave`, bounded" says (14.1.3). Codex: nothing is written.
    fn leave(&mut self, out: &mut Out);
    /// A message is to do and the harness is noted as unusable for `reason` (8.2): write
    /// the harness's own read for that reason and return true; `Usable` comes back as a
    /// fact. False, the default: there is none, and the core tries with the message.
    fn ask(&mut self, reason: &str, out: &mut Out) -> bool;
    /// Before the minute's try, even when a message has already begun (5B.4).
    fn minute(&mut self, out: &mut Out) -> Vec<Fact>;
    /// One line of the harness's output, as facts. The core keeps the line itself with
    /// the first row those facts give, unless that row is a `delta`, or with a `frame`
    /// row when they give none (4.1).
    fn read(&mut self, line: &[u8], out: &mut Out) -> Vec<Fact>;
}
// The adapters' table: one adapter per harness name, made from the launch and the
// environment the host built once (5.1).
pub fn make(harness: &str, launch: &Launch, environment: &Environment) -> Result<Box<dyn Adapter>, String>;
pub enum Fact {
    Up { session, model, version, guide }, Failed { reason },
                                    // guide: the hash of the guide a new session was given
    Model(String),                  // the session reports its model after "up"
    TurnStarted { turn }, TurnEnded { turn, how, usage, diff },
    Reverted { turn },              // a revert the harness took removed that ended turn
    Log(String),                    // host diagnostic only
    Echo { entry, turn },           // the harness names a prompt's turn; it ends nothing (5.2)
    Refused { entry, error },       // the write answered with an error that is not Unusable
    ModelOutput { turn },           // the model began an item of output in that turn
    Request { instance, id, turn, kind, holds, expires, .. },
                                    // instance: the adapter's number of it, 1, 2, ...;
                                    // holds: false for an offer nobody waits on;
                                    // expires: its time limit, if any (4.5)
    Resolved { instance },          // the request: the harness says it is over (5.5)
    AnswerRefused { instance },     // the answer written to it: refused outright
    Output(Event), Unusable { reason, text, of }, Usable, Notice { text, level, show }, Compacted,
                                    // Unusable: before the TurnEnded of the turn that failed so
                                    // (of: Turn { turn }), or for a write answered so, in
                                    // Refused's place (of: Write { entry });
                                    // Usable: the read of `ask` said yes (8.2); the core ends the
                                    // note itself at the model's first output
}
```

**An adapter's own, behind the seam: Codex's revert** (delivery.md section 10, row 1a;
measured with 0.174.0 on a local stand-in of the model). A failed prompt stays in Codex's
thread, so each try after it would put one more copy of the message before the model. The
Codex adapter removes it, and nothing of the core, the frames or the trait knows but the
fact `Reverted`:

- **When.** A turn ended failed with an error of the list (8.2) read for that turn (the
  end of another turn leaves it), no frame named it but those an empty failed turn
  consists of, and it is still the tip: the adapter named no turn after it; and a
  thread was given (lines of the harness read before the reply to `thread/start` or
  `thread/resume` revert nothing: there is no thread to name). Then
  it writes `thread/revert {threadId, beforeTurnId: that turn}`. `beforeTurnId` removes
  that turn and every later one, and Codex can start a turn by itself (5.4): a turn that is
  no longer the tip is not reverted, and the try after it adds one copy.
- **The frames an empty failed turn consists of** are measured, on 0.174.0, by T7 (a turn
  that fails at once with the usage error): the reply to our `turn/start`, `turn/started`,
  the `userMessage` item (`item/started`, `item/completed`), `error` and `turn/completed`.
  The same turn also sent frames that name no turn (`thread/status/changed`,
  `account/rateLimits/updated`) and `thread/readState/changed`, whose turn is only inside
  its read state; a frame names a turn by `turnId` or `turn.id`. **Every other frame that
  names the turn, a notification or a request of the harness, keeps it** (no token usage
  and no diff came in that turn): an item of the model of any kind, on `ModelOutput`'s list
  (5.2) or not, a delta, a plan or a diff, a request, a notification of no known kind. That
  is wider than the model's output on purpose: it is work the revert would remove from the
  thread while its rows stay in the agent's file. Such a turn is not reverted; its message
  is still to do again, and the try adds one copy of the prompt. The cautious branch: a
  copy may stay, work is never removed. A frame of the empty turn counted as speaking would
  stop every revert, and the copies come back; T7 on the real binary holds that the
  measured turn is reverted.
- **The facts are not held.** `Unusable` and the turn's end go to the core at once, so the
  message is to do before anything else can happen. What the adapter holds is its own next
  write: **no `turn/start` is written while a revert has no reply**; the one asked for
  meanwhile is written when the last reply comes, whatever it says. Each call names
  its own turn, so a reply concerns only that turn even if another tip has since failed.
- **The harness dies while the revert has no reply**: the message is to do already, and
  stays so. A try whose `turn/start` was held at that moment is begun and ends `unknown`,
  as any begun message of a harness that died, though no byte of it was written
  (accepted: it needs a death inside the revert's round trip and a message in it).
- **No reply ever**: the held `turn/start` is never written; its message stays begun and
  the agent is not free. The way out is the close (decision 87); no timer is added.
- **After a restart** nothing of a start before it is reverted: what failed is known in
  that start's memory only. A turn left unreverted that way costs one copy, once.
- **A revert Codex took** removed the turn: its id names nothing any more, in the adapter
  (a frame that names it names it anew) or in the core (the fact `Reverted {turn}`, and the
  core forgets that harness turn). Nothing else of the turn is undone.
- **A revert refused or failed** is in the agent's file as the frame it is, and changes
  nothing else: the next try adds a copy. Codex refuses it on a thread of the legacy
  history (-32600); workriver makes no such thread (0.174.0, the oldest version the adapter
  starts, makes paginated threads by default) and migrates none, so nothing is built for
  one.
- What the measurement showed besides: the reverted turn's lines stay in Codex's rollout
  files on disk, which grow with each try; the thread's view and the model's next input do
  not have them.

What the core already does because Claude needs it (N0), so that N3 adds an adapter and
nothing else:

| Claude, measured in N0 | Already in the core |
|---|---|
| An approval arrives after `result`; a turn starts with no prompt; an empty result comes while input closes | Turns are spans (4.5); several requests open at once; a harness turn that ends with nothing in it changes nothing |
| An interrupt's receipt succeeds though the turn had finished | A stop is `effect` when the interrupt was written or the turn has ended; nothing is said of whether it stopped the turn |
| A span can hold only open requests, with no harness turn (the approval after `result`) | A stop is the adapter's to carry out (4.5): the core never assumes a harness turn to interrupt. For Claude: refuse the open requests. **Not taken (N3.1 and N3.2, 5B.7)**: it contradicts 4.5 (a stop of a span that holds requests only stays to do), and on 2.1.340 every request measured came inside a turn of ours, whose interrupt cancels its open requests itself (s5, s8) |
| Options a person reads | A known option travels as its id and the page writes the text (3.3); the adapter makes no text of the interface |
| A single classifier refusal has no request; the third in a row is one | `notice` with `show`: S8 and X9's message. A request is a request, whatever its reason (`why_kind`). **N0's, 2.1.329 to 2.1.332; not seen on 2.1.340 (5A.3 row 8, l2). N3.2 (5B.7): such a request would be a `can_use_tool` and a request of kind `tool`; nothing of its own** |
| Tool children are not in `claude`'s group; MCP servers are | The close is the snapshot (parent, session, the marker), then the normal exit, the group, and what is tied (6.1). Which of the ties holds a harness's processes is each adapter's to measure: for Codex the tool shell is tied by its parent alone |
| The model asks the user a question (`AskUserQuestion`) | A request of kind `question` with the flat `form` of 5.5; the card is the same |
| A single classifier refusal has no request (above) | If Claude offers a way to allow one retry, it is a request that holds nothing, with a time limit, as Codex's `denied` (4.5, 5.5); if not, the `notice` stands. **The probe ahead of N3 found none in the two places it looked** (the CLI's help and the handshake's capabilities; an API key, 2.1.336; 10.1, row 9) |
| The user's login-shell PATH decides whether hooks and MCP servers work | 2.1, 2.4. The probe ahead of N3 saw four hooks find an executable on the login shell's PATH (10.1, row 11); its MCP servers were started by an absolute path, so it shows nothing of the PATH for them |
| Resume is an argument (`--resume`) | `command` sees `launch.resume` |
| The handshake cannot show that approvals, stop or resume work | Nothing is refused at the handshake; the behaviour test is N3's |
| `rate_limit_event` | A named rejection is evidence for `quota` only with the error and failed result of 5B.4. No event gives `Usable` |
| A sub-agent's frames carry `agent_id` | `source` on any event |

N3 must give 5.6's three answers for Claude. Whether a harness deduplicates prompts by
id is not part of the seam: nothing of N2 would use it (a begun message is never begun
again, [delivery.md](delivery.md) R5), and an adapter says it when something does. The probe ahead of N3 measured a completed
input only (10.1, row 1), which is not the case this is for: Claude's answer is N3's.

**What N3's design must answer, with no change to the core or the frames.** Where the
probe ahead of N3 measured something of a question, the row says so and 10.1 has it.
**Every row is open**, and 10.1's list adds to them.

| Question | Why |
|---|---|
| Claude's interrupt names no turn. When the sidecar's view lags, it can hit the next turn Claude started by itself. What is reported then? **Measured (10.1, row 4): four interrupts had a receipt; no field naming a turn was found at the top level of three requests, and the top-level fields of the main `result` whose name holds "turn" were counts. The fields were picked by name. Open** | A stop's delivery claims no turn's end: it is done at the interrupt's write (4.5) |
| A new Claude session's id may not be known before its first turn. How is `session` given at "up"? (Claude takes a `--session-id` of the caller's choosing.) **Measured (10.1, row 7): in two starts left 2 s without an input, the id the caller chose was in no frame. Open, with what shows that a resume took. Answered (5B.1): `--session-id` of ours, and "up" is the handshake's answer** | X11 completes a launch on the first `state` with the session; "up" must not have to wait for a turn |
| What completes an answer's exchange, what says that a request is over, and what refuses an answer's write (5.5, for Claude). **Measured (10.1, row 5): a tool result that names the tool use came for a command that was not allowed; a cancellation carried the request's id. Answered (5B.7)**: the answer is a reply, complete at its write; `control_cancel_request` and the CLI's echo of our answer say that the request is over; nothing refuses a reply | The same rule: the harness's own word that the request is over, and nothing concluded about what it did with an answer (the decision of 2026-12-06 on answers) |
| How the guide reaches a resumed session (5.1's table, for Claude). **Measured (10.1, row 8): in three resumes the answers did not follow a guide given with the resume. Answered (5B.1)**: a changed one goes before the next message, and the resume's argument holds from the next compaction on | A resumed session may hold an old guide |
| Which of Claude's errors mean that it cannot be used now, and whether it has a read for any of them (8.2). **Answered in 5B.4** | The note, the once-a-minute look and `hello.unusable` are the core's; the reason and the read are the adapter's |
| What names Claude's turn, so that a stop can be carried out (4.5)? Can Claude end a span that holds requests only, with no turn of its own running? | When a stop is begun is the core's, from the fact "the harness's turn, by its id", which is the adapter's. Until the adapter gives it a stop stays to do. If Claude can end a span with no turn of its own, the adapter says so by one more fact; nothing of N2 needs it. **Measured (10.1, row 4): no field naming a turn at the top level of three requests; the main `result`'s top-level fields whose name holds "turn" were counts; the fields were picked by name, and nothing else was looked at. Open** |
| How Claude is asked to exit, and what its normal exit leaves (6.1 step 4, for Codex: the closed input, and the exit probe). **Measured (10.1, row 10): a closed input alone ended it with status 0 in seven runs, within 0.13 s when idle and after 2.6 to 3.9 s with a command running or an approval pending. Open** | `leave` is the adapter's. The close ends what is tied whatever the answer; the answer says what the page should expect to see `alive` |

### 10.1 Measured ahead of N3: the direct CLI

One probe ran before N3's detailed design. Its report is `spikes/n3-ahead/REPORT.md` on
the branch `spike/n3-ahead` (commit 7b81d83; never merged). **This section says what
that report measured, with its counts and its limits, and nothing a measurement does not
carry.** A consequence is written only where a rule this design already has gives it,
and the rule's place is named. Everything else is a question at the end, for N3's
detailed design: nothing here decides it.

**Its conditions, which bound every row below.** `claude` 2.1.336, macOS, the two-way
JSON stream with `--replay-user-messages` and permission prompts on stdio, a temporary
configuration, home and project, fixture tools. **An API key, not a subscription login**
(`system/init` said so before the first probe). The live rows asked for one model
(Sonnet). **80 user frames were sent in all**: that number counts frames, with the failed,
the interrupted and the deliberately repeated ones, not turns that ran. A first key
failed at the model (HTTP 400): what was run with it is kept as an observation of the
local transport (a write, an echo, a hook, a handshake with an MCP server) and shows
nothing of a model's success.

| # | Measured (runs) | What it does not show | An existing rule that speaks of it |
|---|---|---|---|
| 1 | **An input that had completed, sent again with the same UUID, was echoed and its effect was not repeated.** Three sequences A, B, A in one process (A and B the same text, two UUIDs; the effect a byte appended to a file): the file held 1, 2, 2 bytes each time. The repeated A was echoed, with no assistant frame and no `result` in the 15 s watched. Once more after a resume in a new process: A again left 2; a new UUID made 3 | Exactly-once through a failure. A repeat of an input that had **not** completed (cut before its echo, or during its turn) was never sent | [delivery.md](delivery.md) R5 and 5.3 here: a begun message is not written again; the accepted gap stands (decision 123: a loss of power can lose "begun", and then one message that was written is written a second time). The three sequences are evidence for an input that had completed, and for no other |
| 2 | **In the crash windows sampled, the write left no row and the echo did.** The CLI was killed at three points, six times each, and the session's own file read for the input's UUID: before the write 0 of 6 (an unsent UUID, the control); right after the write was flushed 0 of 6; right after the matching echo was read 6 of 6 | That the turn ran, that a tool had its effect or that an answer was taken: the echo shows a user row and no more. Other moments than these three | 4.2: "begun" is durable before the first byte, and an entry begun without its evidence ends `unknown` when the harness process is gone. Which output is the model's first, for Claude, is N3's to state ([delivery.md](delivery.md) section 5) |
| 3 | **A resumed process, left idle, said nothing of the past.** After each of those 18 kills a new process resumed the session and was watched for 1 s with no input: only the handshake's answer came, never the input's UUID. Three more kills with a permission request pending: the resumed process did not ask again in the 3 s watched, and the command's file was not made | Anything beyond the resumed process's own output in those 1 s and 3 s. What the model does with the history once it is given an input | 5.6 as it stands: no sidecar reads history to settle anything; an `unknown` of a dead sidecar stays `unknown` ([delivery.md](delivery.md) R5). The measurement changes none of it |
| 4 | **An interrupt had a receipt. No turn was found in the places looked at.** Six trials in which a sub-agent in the background asked for a permission **after** the main `result`, each such request with its agent id. Four had an interrupt, each with a matching receipt: two before the next input, two after the next input had been written (in the stricter one that input's echo had not come in 5 s). **In all four the driver also denied the pending request**, and the file was absent. The two controls without an interrupt: a denial alone, no file; an approval of the exact command alone, the file. Three requests were read field by field: none had a field naming a turn at its top level, and the main `result`'s fields with "turn" in their name were counts | **That an interrupt stopped anything**: with the denial in every one of the four, the absent file is the denial's effect as much as the interrupt's. Which turn an interrupt ended. That the next turn had begun because its input was written. A turn in the receipt's other fields, in a request below its top level, or in any other frame: not looked at | Section 10's first table, second row: a stop's outcome is "the interrupt was issued", and whether it stopped the turn is the span's end. What names Claude's turn is a question below |
| 5 | **Neither the write of an answer nor a tool result that names the tool use showed that the answer had its effect.** Two races of "allow" against an interrupt, one in each order: both times the tool result for that tool use came with an error and no file was made; only with the interrupt first did a cancellation come that carried the request's id. Two commands asked for in parallel (1 run): one request came within the 5 s it was held, the second only after the first was approved; the two request ids differed; **both tool-use ids appeared in tool results, and only the first command's file was made**; the second was absent after an interrupt and then a denial. A question of the model (`AskUserQuestion`): answered, the answer was in the final text (1); interrupted unanswered, a cancellation frame and an error result (1) | Two requests held open at once. More than one run of each condition. That a tool-use id is the request's id, or evidence for it: the two are different ids, and a result naming the tool use came for the command that was never allowed | 5.5: nothing is concluded about an answer from a tool result or from the order of frames (the decision of 2026-12-06 on answers). What says that a request is over, for Claude, is a question below |
| 6 | **The processes looked at carried `CLAUDE_CODE_SESSION_ID`, the session's id; two names for a turn were absent.** Four tool processes (two in the foreground, two detached in the turn before): all four had it equal to the session; `CLAUDE_CODE_TURN_ID` and `CLAUDE_TURN_ID` were in none. A child detached in one turn wrote 0.97 s before the next turn's tool did, with the same value. Every MCP server instrumented had it too, and no `CLAUDE_SESSION_ID` | A sweep by it: no process was looked for system-wide. A carrier of the turn under any other name. Which start of a session a process is of | Nothing: no variable of a harness's own is read (6.2) |
| 7 | **In two starts the session id the caller chose was in no frame before the first input.** Both were left idle 2 s. In one traced start the first frame that held the id after an input was `command_lifecycle` | A longer wait. Whether `system/init` comes before the first input: the probe looked for the id, not for that frame. **That the CLI took the id asked for in general, or what it does with one it cannot take: no control with an invalid id or an invalid resume was run** | None gives a consequence. "The session at "up"", below |
| 8 | **In three resumes a guide given with the resume did not change the answers.** Two resumes with another guide in `--append-system-prompt`: the old conversation's word (VIOLET) came back and the new guide's word (RIVER) did not. One controlled sequence of three launches: the first, with the original guide, answered AMBER and VIOLET; its resume with the new guide answered AMBER and VIOLET again; a new session with the new guide and the same question answered RIVER, without VIOLET | What instructions the model was given at the resume: only answers were read. Whether the argument was dropped or was taken and outweighed. A resume with no such argument. Any other source of instructions | 5.1 records the same of Codex and has a rule for it, which is Claude's too (5B.1). "The guide at a resume", below |
| 9 | **Six denials were six notices; two of them stated the classifier as the reason.** `auto` mode, a rule of the probe's that denies one file. Three sequences of two attempts, each a new input: six `permission_denied` notices, no request, no file. The two notices of the last sequence stated the classifier as the reason; for the other four no reason is reported. Neither the installed CLI's help nor the capabilities read at the handshake named an operation that allows one denied action | A third denial in a row. A subscription login: its classifier, its modes and its rate-limit events may differ. An operation that is not in those two places | Section 10's first table: "if not, the `notice` stands" |
| 10 | **A closed input alone ended the CLI, with status 0, seven times.** Idle: 0.018 and 0.129 s. While a short command ran: 3.67, 3.76 and 3.93 s, and each command had finished its last write. With a permission request pending: 2.61 and 3.64 s, and the command's file was not made. Before the close the CLI's tree had 1, 4 and 1 processes; none of those lived after the exit | A deadline. A long command. **Anything of a signal in a close**: only the closed input was tried. Every descendant: no leftover was looked for | 6.1 steps 4 and 5 as they stand: the harness is asked to exit in its adapter's way and its input is closed; "at the leader's exit, or 1 s after the input was closed, TERM; 2 s after that, KILL". Five of the seven exits came later than 1 s. What a TERM in that second does to the CLI was not measured |
| 11 | **Four local starts: the MCP server's helper was not in the argument list the probe built for its wrapper; four hooks found the login PATH's executable; four MCP servers were initialized; one was called.** A login profile that prints a greeting and adds a directory: four `SessionStart` hooks found the executable there and wrote their file. Four MCP servers configured in the project's file, each by an interpreter's and a script's absolute path, got `initialize` and `tools/list`. Two of the four starts were with the key that failed at the model and a third had a permission request left unanswered: **only the fourth completed a `tools/call`**, after its permission was answered | The arguments of the CLI itself, after the wrapper: they were not read. That the PATH decides whether an MCP server starts: these were started by absolute paths. Other shells. A user-level or managed configuration. More than one call | 2.1 and 2.4 (the PATH taken from the login shell, a greeting kept out of it); the `Adapter` trait's "no MCP configuration in the arguments" |

#### The session at "up"

At the time of the probe, X11 completed a launch on the first report that
the harness was up, "with its session, model and version" (see 5B.1 for the later model rule), and
`agent.session` is "the harness's own session id" (data.md). runtime.md 8 then listed the session among
what the handshake could check, in `system/init`, and its command named no `--session-id`.

What row 7 adds is one fact: in two starts, 2 s each, the session id the caller chose
was in no frame before an input. The probe looked for that value; a frame that held
another session value would not have been noticed. It does not say where the session of "up"
comes from, and choosing the id is not evidence that the harness took it. The questions
are in the list below (the fourth).

#### The guide at a resume

What the design says now: 5.1's table, written for Codex. Its third row was measured
there (`thread/resume` accepts the instructions and the model's next request still
carries the old guide, or none) and has a rule: while the session's recorded guide
differs, the adapter puts this binary's guide before the text of the next prompt it
writes, the `prompt` row carries the hash, and only that message's `effect` makes the
hash the session's recorded guide.

What row 8 adds: in three resumes of Claude the answers did not follow the guide given
with the resume. It does not say what the resumed session holds. Learnt since (5A.3
row 17): the guide it has at the resume (the start's, or what an earlier compaction left
it with) until its next automatic compaction, then the one of the resume's argument, or
none. So Claude's adapter takes 5.1's third row and gives the guide at a resume too
(5B.1).

Two things an existing rule gives:

- **Which message carries the guide is the existing order's to say**, and nothing new:
  the next message begun ([delivery.md](delivery.md) section 5). The restart message of
  section 9 is a message of order number 1000 with the written number of the moment it
  is written. The order is the order number first, then the written number: a message
  of 1000 that waited before the restart goes before it; one of 2000 to 4000 goes after
  it, however long it waited. **The guide goes with the message that is in fact begun
  first**, whichever that is.
- **The recorded hash says which guide's delivery last ended `effect`** (5.1). It does
  not say what the model is given at a later
  resume, whether an older instruction is still in force, or which of two the model
  follows.

#### Not tested

- **A quota used up, and its reset**: nothing was run to exhaustion. Which of Claude's
  errors mean that it cannot be used now, and whether it has a read (8.2), is open.
- **Two approvals held open at once**: no run had both open (row 5).
- **A subscription login.** Every row is from an API key. Rate-limit events, the
  classifier's modes and what it denies, and what an account is entitled to may differ.
  **N0 saw, on a subscription and on 2.1.329 to 2.1.332, a request at the third denial
  in a row** (runtime.md 8): this probe ran two in a row and no third, so that stands as
  N0's and is to be seen again on the present version, not found anew.
- A repeat of an input that was cut before its echo (row 1).
- **A TERM in a close, alone or after `leave` and the closed input, and what it leaves**
  (row 10). A kill of the CLI was done, at the crash windows and with a request pending
  (rows 2 and 3): that is evidence of a crash, not of a close.
- A resume or a session id the CLI cannot take (row 7).
- Linux. Another version than 2.1.336, another model.

#### Open for N3's detailed design

Questions these rows leave or raise. None is settled here, and none gets a rule here.
Each is answered, or said to be still open, from N3.0's measurements of 2.1.340 in 5A.4.

1. **What names Claude's turn**, when none was found in the places looked at (row 4)?
   The same question for every fact that carries a turn, not only for a stop:
   - `Echo { entry, turn }`: the span a message's echo is in (4.5);
   - `Request { id, turn, .. }`: the span of a request that comes after a `result`, or
     from a sub-agent (row 4);
   - `TurnStarted` and `TurnEnded { turn, .. }`: where a span ends, and so where a
     message's and a stop's evidence are looked for.
   Which output is the model's first and what a refused prompt is, for Claude, are the
   adapter's to say ([delivery.md](delivery.md) section 5).
2. **A stop** (4.5: begun only for a harness turn the harness has named). What is
   reported when an interrupt written for one turn meets the next? **A span that holds
   requests only**: section 10's first table says "for Claude: refuse the open
   requests", 4.5 says a stop of such a span stays to do and that no adapter of N2 can end
   one. Which requests are refused, and when is that span ended?
3. **An input that meets a running turn**: a turn Claude started by itself, or a
   sub-agent's request still open. To which span do its echo and its output belong?
   (Row 4's next input, written before an interrupt, had no echo in 5 s.)
4. **The session.** Three pieces of evidence, each open: for "up" (the handshake's
   answer alone, or a frame that names the session: before an input the id the caller
   chose was in no frame, and no other value was looked for); for `resumed` (what shows that a resume took, when no invalid resume was
   run); for the id (the harness's own word, or the one asked for with `--session-id`,
   which runtime.md 8's command does not list). And one ending: **if a resume turns out
   to have failed only after the first input**, the launch is already complete, the
   session is recorded and X11 has posted the message "your session was resumed"
   (section 9), which by then either is still to do or was written: how does each
   end? Also: can a session that was never given an input be resumed, and
   where do `runs_model` and `runs_version` come from at "up"?
5. **The guide.** Does Claude's adapter take 5.1's third row? What is passed in the
   argument at a resume: this binary's guide, the recorded one, or none? One of the
   three was run: a new guide in the argument, three resumes (row 8); a resume with
   the old guide or with none was not. Not run at all: a guide put before a prompt's
   text (is it followed?), and whether it reaches the model again after a second
   resume or after a compaction.
6. **What is `Resolved` for a request** (5.5): which frame of Claude's says that a
   request is over? Is a cancellation that carries the request's id one (row 5)? What,
   if anything, is an error reply to an answer's write (`AnswerRefused`)?
7. **What does `leave` write** (6.1 step 4), and what ends the CLI in a close when a
   command runs or a request is open (row 10)? An interrupt has a receipt (row 4); a
   closed input after an interrupt was not run.
8. Is `CLAUDE_CODE_SESSION_ID` among the harness's per-session variables that 2.4
   removes? Row 6 shows it on fixture processes.
9. **Deduplication** (5.6's second answer): row 1 is a completed input only.
10. **The classifier.** Whether a single denial can be allowed one retry is unknown:
    none was found in two places, under an API key (row 9). Apart from that, N0's
    request at the third denial is to be seen again on the present version and login.
11. **A post's turn**: is there a carrier other than the two variable names looked for
    (row 6)?

### 10.2 ACP is the general path; what of the seam is one harness's own

The user's decisions of 2026-12-06: «本来acp就是正式的路径， codex和claude code不官方支持才做的
单独适配啊»; «现在workriver用到的接口 都必须acp能实现»; «我说的是必须能通过acp实现 包括 使用acp的扩展».

- **ACP is the path to a harness.** Codex and Claude Code have adapters of their own
  because neither supports ACP officially; a harness that speaks ACP gets the one ACP
  adapter and nothing of its own.
- **Everything workriver uses of a harness must be reachable through ACP, its
  extension points included.** So nothing in the core, the services or the page may
  depend on a thing only Codex's or Claude's own protocol has.
- **A thing that needs an extension is used when the agent has it, and its absence is
  no error.** An extension is two-sided: the agent must implement it. The adapter says
  what it has by the facts it gives; a fact never given leaves its feature out and
  fails nothing. No start is refused for a missing extension or capability.
- **An ACP harness gets the CLI's path, the token and the address through its
  environment, as the others do**: the sidecar starts the agent's process with them.
  What the agent's own shells inherit is the agent's affair; whether anything is to
  check it after the start is the ACP adapter's design to say.

The seam (the trait above), checked against stable ACP v1 by its schema; no ACP agent
was run. "Base" is in the base protocol, "capability" behind one the agent may offer,
"extension" only by a method or field both sides add.

| Of the seam | ACP | So |
|---|---|---|
| `command`, `begin`, `Up`, `Failed`; `prompt` as text; `read` of deltas, thoughts, tool calls and their diffs; `Request` for a permission and its options; `answer` as the reply to that request; a turn's start and end for a prompt of ours; `Refused`; a frame kept whole | Base | General |
| A resumed session; the guide at system priority; a question's form; a sub-agent's source; `Notice`; `Compacted`; `leave` as the session's close | Capability | Used when offered. Without resume: a load whose replay is no evidence, else a new session, `resumed: false`. With the system prompt: the guide at each load and resume too. Without it: the guide rides in the prompt, as it does for a guide that changed, and a compaction can lose it (below). Without close: the process is ended as every harness is (6.1) |
| `Fact::Echo` (the harness names a prompt's turn by the prompt's id), `Fact::Accepted` (its answer to the write names it) | Extension | **`Echo`: Codex's and Claude's; `Accepted`: Codex's.** They end nothing. What ends a message is base: `ModelOutput` (`effect`), or the end of the turn it started with none (`no_output`; for ACP the reply to `session/prompt`, with any stop reason), so every written prompt has an end |
| A prompt that meets a turn the harness started by itself joins it (5.3) | Extension | **Codex's.** What another harness does with it is its adapter's to say; "free" is the sidecar's own and general ([delivery.md](delivery.md) section 5) |
| `stop`, "only for a turn the harness has named"; its reply | Base, as a notification with no reply | The turn a stop names is **what the adapter can address a stop with**: Codex's own turn id, read from its frames; for ACP the session, from the prompt's write on. That it has to wait for a naming (decision 137) is Codex's. A stop's end needs no reply (4.5), so the two facts of a reply to an interrupt are gone from the seam |
| `Resolved`, `AnswerRefused` | Extension | **Codex's.** Rule E settles an answer at its write or its call's reply, and these two only where an adapter has them (14.1.3) |
| `Request.holds` false, `expires`; the `denied` card and its one retry | Extension | **Codex's.** No card where the harness has no such call |
| `TurnEnded.usage` as a turn's exact tokens; `TurnEnded.diff` as the turn's whole diff | Extension | **Codex's.** Absent otherwise: the session's usage as the harness gives it, and each tool's own diff, are base |
| `Unusable`, `Usable`, `ask` | Extension | Each adapter's own list and read (8.2). Without `Unusable` such an error is a failed turn, shown as that. Without a read (`ask` false) the waiting message is the try |
| The approval mode and the sandbox as parameters of a start (5.1) | Extension | **Codex's.** "`auto` only" is what workriver sets on the harnesses it can set. **On an ACP agent workriver neither forces nor chooses a session mode** (the user's decision of 2026-12-06): it sends no `session/set_mode`, the agent is started whatever its mode is, and the mode the agent itself reports (at the session's start, and at each change it announces) is recorded and shown on the agent's row. The requests that come are shown as any other |
| The tool shell's environment set by the harness's own configuration (5.1) | Extension | **Codex's.** Otherwise the agent's process has the values and its shells inherit what the agent passes on, unchecked |
| Process ids, the process tree, the marker read from a process, leftovers (section 6) | Not in ACP | None of it is the adapter's: the host reads the system for a process it started itself, whatever the harness. A tool's process id is mapped for no harness |

**What an ACP adapter owes for the guide.** Read in the protocol's documents, not measured:

- **With the system prompt** (`sessionCapabilities.systemPrompt`): the guide at every load and
  resume, the same as at the start. The protocol asks a client for it: "on `session/load` and
  `session/resume`, Clients SHOULD send the same `systemPrompt` they used when the session was
  created" ([session setup](https://agentclientprotocol.com/protocol/v1/session-setup#system-prompt)).
- **Without it** the guide is an ordinary message, which a compaction can lose even without a
  restart. So that agent needs the sentence after a compaction (5.4), where it reports one. An
  agent may, by a `compaction_update` that ends `completed`, to a client that advertised
  `session.compaction`
  ([prompt turn](https://agentclientprotocol.com/protocol/v1/prompt-turn#session-compaction)).
  How the sentence gets into the turn that goes on is the ACP adapter's design to say.

**Shaped after Codex only, and to be said in the adapter's terms where the text still
says Codex's**: the naming of a turn before a stop can be begun; a message joining a
running turn; the two words about a request; the request that holds nothing; a turn's
exact tokens and whole diff; the read that asks whether the harness can be used again; the start's three parameters; the tool
shell's environment. Each is optional at the seam already or is made so by the rows
above, and no rule of [delivery.md](delivery.md) rests on any of them.

## 11. The one-way doors of N2

| # | The door | Why it is one |
|---|---|---|
| D1 | One sidecar process per start; a dead sidecar is a dead start; no reattaching to a harness (section 1) | "Begun, and the harness process gone, is `unknown`" ([delivery.md](delivery.md) R5), `turn_ended` `unknown` and every recovery path are built on it. Reattaching later would need a harness that survives its pipes and a new meaning for an entry found begun at a start |
| D2 | The spelling of `how`, of an entry's result and reason and of a delivery's `what` (3.3, 3.4) | They are kept in the file (4.1), which every later version reads (D4). Between a sidecar and its machine service the frames are no door: a sidecar is never served by another version of its machine service. What travels on to the data service is `/api/v1/`'s, and changes as that API does: a field not known ignored, any other difference a new protocol refused at `hello` (a frame that does not decode ends its connection), and a delivery whose `what` is of a kind the sidecar does not know ended `not_done`, `cannot_read` (3.2) |
| D3 | The instance directory's lock and `harness.json` are what `dead` is (2.6) | A later version that observed otherwise would call a living old sidecar dead and start a second harness on the same session |
| D4 | The file: `output.sqlite`'s events and entries, `format`, **`event.raw` holding each frame of the harness as received, compressed from format 4 on, a streamed delta's excepted**, and the event kinds with the bodies 4.3 lists, the first `state` after "up" with its session and any model and version reported (4.1, 4.3) | Nothing is deleted, so every later version reads every earlier file |
| D5 | A delivery's id as text (3.4); and `launch:<agent id>/<generation>` in `machine.sqlite` (6.4) | It is in files and in the machine service's parsing of them |
| D6 | A turn is the sidecar's span of activity (4.5) | `agent.turn`, `delivery.turn` and a stop's target are stored |
| D7 | A request's id is its event's `seq`. Its known option ids are `accept`, `accept_session`, `decline`, `cancel`, `amend_exec_policy`, `amend_network_allow`, `amend_network_deny`, `grant_turn`, `grant_session`, `deny`, `approve_retry`; an option with no id of ours is `other:<n>` (5.5) | `approval.request` is stored. The option ids are in stored requests, notices and answers. The page uses them for its labels |
| D8 | The marker's form and its tag (6.2) | Processes carry it across upgrades |
| D9 | `seq` is the order of what a sidecar reports, and the data service applies by position; a sidecar reports only its own start's rows (3.5) | The file's order becomes the order of record; a second source of notices could not be added beside it |
| D10 | The names that are read across versions (below) | The reader and the writer are binaries of different versions |

**Names, one by one.** One-way, because a later version reads what an earlier one wrote
or the reverse:

| Name | Read across versions by |
|---|---|
| `<data>/lock` | An old machine service and a new one must contend for the same lock |
| `<data>/agents/<agent id>/lock` | A new machine service ends a sidecar of before, or observes one it could not end (2.1, D3) |
| `harness.json`: its name and its fields `generation`, `pid`, `start`, `pgid`, `sid` | The same (D3) |
| `launch.json` and its `generation` field | A later machine service reads the fence an earlier one wrote (6.0, B5) |
| `output.sqlite` | D4 |
| `machine.sqlite` | A later machine service reads a sweep's recorded action and outcome (4.1, 6.4) |
| `WORKRIVER_AGENT` | The process list of a new machine service reads the marker of old processes (D8) |

Two-way: every bound and deadline; the remaining fields of `launch.json` (one binary
writes it and reads it at one spawn); the names `WORKRIVER_SIDECAR_TOKEN` and
`WORKRIVER_AGENT_TOKEN` (the same); `WORKRIVER_TOKEN`, `WORKRIVER_HOME` and
`WORKRIVER_PORT` (a shell does not outlive its start, and every start ends with its
machine service); `sidecar.log`; the position's table; the frames between a sidecar and
its machine service (3.2); the adapter interface; which Codex settings a mode maps to.

## 12. What this adds to the N1 seam, and the place for N1's list

Additive only:

| Where | Added |
|---|---|
| `Hello` | `protocol`, `harness`, `head` (the build left them out); `unusable` |
| `Notice` | `seq` on each; `PendingAdded`, `PendingSettled`, `Notice`, `Compacted`, `Head` |
| `Publish` | `EventsAfter(seq)`; `Give`; `Refused` (3.2) |
| `Notice` | `Entry`, `Unusable`, `Usable` (3.3) |
| S1 | With `hello.unusable`: the row carries the fact with that reason; without it: the fact is emptied (8.2; runtime.md section 6). Nothing else of S1 changes |
| What the machine service sends up by itself | Beside a child's exit and a sweep's end: the observation of a look it made again (2.6; [services.md](services.md) 5.2), for whichever of its reasons: the instance lock came free, its repeat while a recorded harness still runs, a `harness.json` with no process reached 5 s |
| The consumer | The position read at S1 and written with each notice's unit; the launch timer it asks the shell for when it first meets a start `starting`, for the time left the machine gave (2.7), and at that timer `Runtime::kill`; an observation at each look the machine service sends, and no timer of its own after `NotKnown` (2.6); the reminder deadlines |
| The trait | Methods added: `kill(agent, generation)` (12.1 below); `processes`, the one read of the machine's processes behind 6.3's list (14.1.2). `SweepTarget` gains `Before`, `Observed` gains `NotStarted` (2.6), a sweep's entry is the list's entry whole (6.3), and an outcome gains `incomplete` and `superseded` (6.0). `Runtime::deadline(agent, generation)`: the time left of the launch's recorded deadline (2.7). `kill` also lets go the lock the runtime keeps for that start's spawn. The other signatures are as built. The real `observe` may signal the recorded harness during one handling without waiting for its exit (6.5, section 13). A marker sweep of a dead start is the started one of runtime.md 12.8 (`sweep` with `Marker`, `Swept` back), not a call that returns the outcome; **a sweep that was started always ends in one `Swept`, its failure included** (12.2 below) |
| Every spawn (X10, a worker's resume, the user's start, a first start) | It waits for the `Swept` of the sweep before a recovery (section 9; decisions 94, 144); a `Swept` for a start the row has left, or whose launch failed, starts none |
| A `denied` card's time limit (decision 100) | Nothing: S4 and X19 settle it on `pending_settled` `withdrawn` as they settle any request the harness withdrew |
| S1 | The restart message with the first accepted binding of a restart outside a pause (section 9, decision 90) |
| data.md 6.1 | The table `agent_position` |

**N1's stand-in is gone, and its list with it.** The consumer was merged on the delivery
module with the real sidecar core in each sidecar's place (the crate's `testing` rig over
a real file and the fake harness); nothing stands in for a sidecar any more, so there is
no list of what a stand-in decided. What was still open at the seam is 12.1 and 12.2.

### 12.1 The seam check before N2.2, finding by finding

The seam was checked before the delivery mechanism was rewritten (decisions 102 to 127)
and before the consumer's three fix rounds. Each of its seven findings against what is
merged now:

| # | The finding | Now | Why, or what is written |
|---|---|---|---|
| 1 | The consumer cannot end its own child at the launch deadline: it holds a number, and `Runtime` has no such method | **Written here** | `Runtime::kill(agent, generation)`: KILL through the handle of the sidecar child the runtime holds for that start; it returns without waiting, the exit comes as `ChildExited`, and a runtime that holds no such child does nothing. Named by agent and start number, not by the child's number: after a consumer's panic the new consumer holds no number while the runtime still holds the handle (2.7), and after a restart of the machine service the same call does nothing: that service ended the sidecars of before at its start (2.1) |
| 2 | `Observed` cannot tell the consumer which of 2.6's waits applies; one 30 s deadline served every `NotKnown` | **Written here** | The trait and `Observed` stay. Whatever answered `NotKnown` owes the next look (2.6): the machine service looks again by itself and sends the observation. The consumer sets no timer after `NotKnown`; its 30 s timer stays for a step of its own that did not complete (a unit that failed) |
| 3 | After a consumer's panic the exit of a child spawned before it is ignored | **Applied** | Built: the exit of a child the consumer does not hold is an observation when the start is the row's, its close is not accounted for and no sidecar is bound |
| 4 | A delivery given to a start that dies has no place to be ended from; chat has no read for it | **Obsolete** | The receipts in chat it speaks of are gone. A delivery is a row of `delivery`, and what a sidecar that is gone had begun is said by the agent's next start ([delivery.md](delivery.md) R7) |
| 5 | The sweep before a recovery has no shape in the seam: no target, and `Swept` names an agent only in a field called `close` | **Part obsolete, part written here** | Obsolete: a `Swept` can no longer be taken for a close's, since a sweep's end acts only through the close its id names ([delivery.md](delivery.md) R8). Written: the field is `of`, "the agent and start it was for"; the target `Before {agent, generation}` (the start being made; 6.4 says how far back it goes) and the spawn that waits for its `Swept` are N2.3's (section 9) |
| 6 | A dead start's close joined the sweep's three lists to the ones its sidecar had recorded, so one process could be both alive and ended | **Obsolete** | Nothing is joined now: which processes a dead start left is not judged from the rows it wrote in the agent's file (6.0). The row's outcome is the sweep's alone |
| 7 | The stand-in wrote a held prompt only after the new connection's first frame; the core wrote it with no connection | **Obsolete** | There is no stand-in. A to-do message is written when the agent is free, with a connection or without (4.4) |

The same check listed nine small differences. **Applied**: the pause and the timer's length
are the shell's settings; one "rows changed" waits at most, a pass-again joins it. **Written
here**: `Launch` gains `harness_path`, read from `machine_harness.path` in the unit that
issues the tokens (the runtime reads no store); the launch timer is a kind of its own, so
no timer needs to carry a time (2.7);
**the queue's handle is made before the runtime and the consumer's thread**, since the
runtime sends into it and the thread calls the runtime (`node` makes the handle, gives it
to the runtime and to `http`, then starts the thread on it). **Decided in 12.2**: a marker
sweep that never reports; a thread of the consumer that ends outside what catches its
panics. **Not this slice's**: the reminders against 8.1 (N2.6); a user's sweep through the
consumer, which needs `inputs` (its slice).

### 12.2 Points deferred to this slice, each by the base rules

| Point | Answer | From |
|---|---|---|
| **A sweep that never reports its end.** The consumer starts each sweep once in its life and forgets it only at its `Swept` | **`Runtime::sweep` always ends in exactly one `Swept`, whatever happened**: `Swept.failed` says why when the sweep could not run to its end (the process list could not be read, its record could not be written, its thread panicked: the runtime catches that and reports). The consumer keeps no deadline for a sweep. On a failed `Swept` it changes no row and asks for a pass again after the pause; the rows still say the sweep is owed, so that pass starts it again | Events first (decision 87): the sweep's own thread can always give the event, so no clock stands in for it. "A reaction of its own that failed runs again after a pause" is the pass's existing rule (runtime.md 12.1); a failed scan is kept apart from an empty one (the leftover acceptance of 2026-11-28) |
| **The death's record on the sidecar's own live `stopped`** | One function records a death, on every path, the live `stopped` among them (runtime.md 12.4) | — |
| **A `starting` start with no close, observed dead.** Nothing observed it again | On the machine start that made the launch, the observation fails it (X11). Only M1 of a different machine start settles the earlier launch and can claim it again in that unit (14.1.1, K4). | — |
| **A stop given while a prompt is written and the harness has not named its turn** | **A stop is begun only when it can be carried out** (the user's decision 137; 4.5). In that window the harness has most likely received the prompt and runs it, so neither "the turn has ended" nor "the stop took effect" would be true. The stop stays to do in the sidecar until the harness names its turn, and is then begun. A stop settles no message. It is `not_done`, `turn_ended` only when its turn ended before it was begun | [delivery.md](delivery.md) section 5 |
| **The thread of the consumer ends** outside what catches a consumer's panic (a panic in the runtime's `hang_up_all`, or in the loop itself) | `node` learns of it (the thread's end) and its `run` returns that error to its caller. **What the data service's process then does is not decided in this slice**: nothing but tests calls `node` yet. Recommended for the slice that builds the process: it exits with a status of its own, and the machine services keep their agents' commands and connect again when it is back (2.5) | runtime.md 12.7 covers a consumer's panic only. A data service with no consumer applies nothing and gives nothing, and "a restart of the data service stops no agent" makes its exit harmless. The user sees it, so it is the user's to confirm |

Points left to N2 by reviews and notes, and where each is answered:

| Point | Answer |
|---|---|
| A superseded connection of the same start and its queued notice | 3.6 |
| A bound on `spawn`, `observe`; concurrency of the runtime's calls | None waits: 2.2, 2.6. A slow spawn is given to a thread (runtime.md 12.1) |
| A launch taken as final too early; tokens issued again beside a living sidecar | Observe first (12.2); the lock taken before anything (2.3); a refused sidecar with no harness exits (2.5) |
| A `lost` row is never looked at again | 2.6: the child's exit, or the lock's event |
| The speculative `working` mark, the `heard` counter, `ASK_AGAIN` | Gone with the subscription; the position replaces `heard` |
| A hung launch before the first `hello`; death with a hung lock | 2.7, 2.6 |
| How soon a sidecar frees its lock after its harness died | 2.8: when its report is written, and no later than the forced end of a close |
| A stop that arrives when a close has arrived for its agent | It is to do, and ends `not_done`, `turn_ended` when the close has ended the harness ([delivery.md](delivery.md) section 5) |
| No `ended` inferred from a `hello` | 3.5: replay |
| A delivery's id as text | 3.4 |
| The write buffer admits the largest `give` | 3.1 |
| S7 for a close by hand | 2.5 |

## 13. The present code, and where this differs from runtime.md's direction

**The present code** (`crates/workriver/src/runtime/acp/`, built for the earlier model):

| Path | |
|---|---|
| `host/close.rs` (the `WNOWAIT` hold, the group's members, the signals in one deadline) | **Carried** into the sidecar's close |
| `host/instance.rs`: the directory's checks (owner, mode 700) and the lock | **Carried.** `host.key`, the proof and `marker_tag` from the key **go** (identity is the token; the tag is 6.2's) |
| `common/process.rs`: `marker`, `environment` (both systems), `started_at`, `marked`, `marked_state`, `signal_marked` | **Carried** as they are: they already read `KERN_PROCARGS2` and `/proc`, and already tell "withheld" from "none". The caller-chain half of that file goes with Herdr |
| `server/hosted/leftovers.rs` | **Rewritten** over 6.3 and 6.4; its marker parsing is carried |
| `codex/mod.rs`: the handshake, the three approval kinds' fields, the item and diff handling, sub-agent sources | **Material, rewritten**: it projects onto an ACP subset and answers calls. `check_config`, `check_layer`, `read_billing` **go** (the user's decision of 2026-11-29) |
| `codex/tests.rs`, `tests/hosted.rs`, `tests/__fixtures__/hosted_app_server.rs` | **Material** for N2.4's scripted app-server |
| `wire.rs` (line reading with a bound, non-blocking pipes) | **Carried** for the harness's pipes |
| `host/mod.rs` (a Unix socket the service calls into, prompt and answer as calls with replies), `host/peer.rs`, `service.rs`, `side.rs` | **Go**: the sidecar connects and is given |
| `journal.rs`, `journal/` | **Go** (the JSONL journal); the reader's bounded paging is the idea kept in section 7 |
| `server/hosted/` (`mod.rs`, `lifecycle.rs`) | **Go**: `agents` is the owner |

**Differences from runtime.md**, including decision 88's exception in section 12:

| runtime.md | Said | Now |
|---|---|---|
| §2 | Reads `read`, `request`, and `events {after}` as a read | No read messages: the machine service reads the file. `events {after}` is the replay's start, and nothing is answered |
| §2, §12.7 | "N2 says whether a sidecar can come back to a living harness" | It cannot (D1) |
| §3 | The instance directory holds "the bodies of large approval requests" | They are `request` events of the file |
| §5 | The marker's tag | The data directory's own, random, kept in `<data>/tag` (6.2); the parent relation and the session as ties at a close (6.1) |
| §5 | "Ending leftover processes is the user's alone" | It stands for what is listed as a leftover, with the exceptions the user decided: the machine service ends a recorded harness whose sidecar is certainly gone (decision 88; 6.5) and, at its own start, the sidecars of before (2.1), and what a dead start left is ended before its agent is recovered (decision 94; section 9) |
| §5 | "Unverifiable processes are not signalled" | At a close, a process tied by the tree read while the harness lived, or by its session, is ended whether its marker can be read or not (decision 93; 6.1). Where only a marker ties a process (a crash, a sweep) one that cannot be read is still not signalled. runtime.md section 5 is changed to say so |
| §5 | Measured for Claude: MCP servers are in the harness's group; the marker reaches the tool shell and MCP servers | For Codex neither holds (measured in N2.0): an MCP server leads its own group and has no marker unless the start forwards it; the tool shell leads its own session with its environment withheld (6.1, 6.2) |
| §7 | A failed resume: "a new session whose first prompt is the mechanism guide and the output of `workriver brief`" | The guide is a new thread's instructions and tells the agent to run `workriver brief`; for a resumed thread that holds another guide it is the head of the first prompt written (5.1); the restart is told by an ordinary message (section 9; decision 90), after what the dead start left was ended (decision 94). Nothing is written to the agent that is not a delivery |
| §12.1 item 4 | A sweep starts separately and its completion is an event | The signal in 6.5 is sent by the machine service in its look. It waits for no exit, and the observation goes up its one queue ([services.md](services.md) 4.1), so no `hello` can come between the observation and its write |
| §12.2 | `NotKnown` signals no process | With the sidecar certainly gone, 6.5 permits a signal only to its rechecked harness. The observation still answers `NotKnown` while it lives. The signal itself changes no row |
| §12.8 | `observe` is a local observation | The real runtime can send the signal in 6.5. The method signature and the stand-in stay the same |
| §12.2 | Observe an unbound agent again at a deadline | Observe on child exit or lock release. With the lock free, recheck a live harness or wait for a file that names the start alone to reach 5 s (2.6) |
| §12.2 | A `starting` row, `NotKnown`: "stays `starting`" with the end left open | 2.7 |

## 14. Slices, acceptance, and what is open

### 14.1 The slices

Each is its own branch and review. "Scripted" is the probe's local Responses stream under
the real `codex`; "fake harness" is a test program that speaks a ten-line protocol through
a test adapter, so the core is tested with no Codex at all.

The rows below say what each slice was planned or built to do. The delivery cases of
N2.1 to N2.3 are written from [delivery.md](delivery.md) sections 7 and 8 when the new
piece is planned ([services.md](services.md) section 11.3); the Codex adapter's, the
once-a-minute look included, are in 14.1.3.

| # | Builds | Proves | Makes real |
|---|---|---|---|
| **N2.0** (a spike) | Nothing kept: the questions 5.1 still lists (every kind of server request; the session, group and readable environment of Codex's tool shells and MCP servers; the marker for MCP servers; the echo at a 429; the item states that prove an answer and what else can resolve a request before its response; the idle rate-limit push, signed in; what an automatic review's refusal sends; managed settings and shell start-up files) | The fallbacks of 5.1 that still depend on an answer | **Done**: 5.1's second table, 5.5, 6.1 and 6.2 are written from it; it gave decisions 92 and 93 their facts and found the question that decision 91 answers. Two probes followed it: one retry after a denial (5.5), what a normal exit leaves (6.1) |
| **N2.1** | `workriver-sidecar`: **the core as a function of one input (4.4)** and the loop around it; the file, the entries (4.1, 4.2), turns as spans, the notices in `seq` order of the sidecar's own start, the protocol's types, what it does with what it does not know (3.2); the fake harness; **a test endpoint** (a WebSocket server of the tests that speaks the fixture frames); **the frames as JSON fixtures both sides' tests read**; **a `tool` row's `pid`, `start` and `sid`** (decision 97, added after its first build: the fake adapter gives a pid, the loop reads the other two); **`event.raw` and `frame` rows** (decision 98, the same) | A `tool` row of a living process has the three, and one of a process already gone has `pid` alone; **every line the fake harness wrote, but a delta's, is in exactly one row's `raw`, byte for byte, a line that gives no event and one that is not UTF-8 included; a delta's line is in no `raw` and its text is in a `delta` row; a page read returns no `raw` unless asked, and returns the `seq` it looked up to when every row it passed was a `frame`**; a `tool` row gets `start` and `sid` only for a process under the harness; one effect; the order of 4.2 under a kill at each step (a fail point named in the environment, the real process killed); a close acting when read; **a file that already holds an earlier start's `closed` and `stopped`: the new start sends none of them**; the lock taken on a retry and refused to a second sidecar; **the file opened read-only after its writer was killed (SIGKILL) mid-write**, and a reader that holds no transaction open | "The protocol's language-neutral tests"; README 9.1 item 23 on disk, the sidecar's half |
| **N2.2** | The machine service's real runtime and the sidecar's entry, **in full in 14.1.1**: `http` with `GET /api/sidecar` alone; `node`, the assembly; in `agents`, the real `Runtime` and the seam's additions of section 12; the tests' `--host`; in the sidecar's core, the stop of decision 137 (4.5) | **The acceptance list of 14.1.1**, with a real sidecar process over the real WebSocket and the fake harness: each kind of delivery end to end; the data service killed and started again stops no agent and applies nothing twice; the machine service killed and started again ends every sidecar of before, starts each agent that may be started once, and from L3 applies the commands it kept; a connection cut against a process killed; a sidecar killed, and the next start only after the old one is settled; both killed; a pass that spawns many; the launch deadline; the entry's refusals and bounds. (N1's invariants test already runs on the real core and the fake harness: it was merged so) | "Connection lost against process dead"; "a restart of the data service that stops no agent and applies no event twice"; [delivery.md](delivery.md) section 8 |
| **N2.3** | **In full in 14.1.2.** Close and sweep: 6.1 to 6.4 (**the runtime's sweep itself**: N2.2's only reports that it failed, 14.1.1), the signals of 6.5, `machine.sqlite`, the process read, the signal as a close by hand; **the close ends what is tied by the tree or the session** (decision 93); **the sweep before a recovery** (`SweepTarget::Before`, section 12), and the spawn that waits for it (decision 94); the force-end's one end and the start button's state (decision 95) | The close fence against a real spawn (a close given at the `hello` starts nothing; a close mid-turn); leftovers in three kinds, each checked again before a signal, with a process that changed identity between the checks; **the marker still read from a process that called `setsid` and from one that forked twice** (the user's acceptance, 2026-11-28); **a child of the harness that leads its own session with no readable marker, and a process under it, are ended by the close after pid and start time are read again, one whose pid was taken by another process is not signalled, and a subtree with another start's marker is ended with the agent, while this directory's machine service and what is under it are never signalled** (6.1; decision 154); a close whose harness is already gone goes by the markers alone; **a recovery ends what the dead start left before the new spawn, never after it, and spawns all the same when something could not be ended** (section 9); after the user's force-end the agent stays ended, and a manager that crashed is recovered (6.4); a hung sidecar ended by the user's sweep and by nothing else; **a harness that outlives its sidecar ended by the machine service, and not signalled when its pid names another process** (6.5); **a close signals neither its own sidecar nor the machine service, by whatever tie, and never a group: a process in the harness's group that is also in the snapshot gets one TERM and one KILL of its own** (6.1 step 6); **after the machine service stopped between a claim and its spawn, the next recovery's sweep ends what the start that really died left; a sweep that never reports fails the launch at the deadline recorded at its ask, an accepted close then settles, and its late `Swept` starts nothing** (2.7, section 9) | "The close fence against a real spawn"; "leftovers in three kinds"; a stop's and a close's lives and failures ([delivery.md](delivery.md) sections 7 and 8) and the sweep's rows of [inputs.md](inputs.md) section 4 |
| **N2.4** | **In full in 14.1.3, which was revised after the measuring and holds where this row says otherwise**: `isBlocking` is not read and a question is given as a request the harness waits on, by choice; "contract test" here means the use cases, and nothing of a run is kept (decision 167). **First, in the core** (the check of slice N2.1): the core settles a request and its answer by the adapter's two words (`Resolved`, `AnswerRefused`: 14.1.3, rule E) and the harness's death alone, and its own inference (a started item, "the turn went on") goes, with the test that held it; a request that holds nothing, and its time limit (4.5); the way for the adapter to give `guide`, `usage`, `diff` and `expires` (4.3); `leave` (6.1 step 4). Then the Codex adapter, scripted: 5.1 to 5.5, 5.8, with **the question mapped to a `form`** (decision 91), **the `denied` card and its one action** (decision 92) | **A request that holds nothing leaves the state and the span as they are; with a time limit it is settled `withdrawn` at the timer with nothing written to the harness, is left to its answer's outcome when one is written and unconfirmed at the timer, and an answer read after the limit is `not_done`, `request_ended`** (the fake harness, a clock the test moves); **the completed item's frame holds all that its deltas streamed, for each kind of item that streams, and whether the replies to `thread/start` and `thread/resume` give back the tool shell's environment** (4.1); a `question` answered and withdrawn settles by the adapter's word alone; **the retry action against the real binary: the call's shape, `{}` as the request's end, one write for an answer delivered twice, an error reply `refused` and the card closed, a timed-out review with no card**; the mapping as a use case for each kind of request and each option it offers, the frames after an answered question, and the effect of a refusal on the turn; **the marker on an stdio MCP server of a user configuration, at a start and at a resume** (6.2); a prompt's evidence ([delivery.md](delivery.md) section 5); no second write; the join (5.3); **an answer racing an interrupt in both orders of writing, and a `resolved` that comes late after a written answer (5.5)**; an unknown server request refused; the 429; **what the model is actually sent as developer and user content, at a start and at a resume** (the guide); usage taken from its own notification | "Per real harness, what its adapter is to say" (5.6) |
| **N2.5** | Approvals through `inputs` (X19), output reads (section 7), `head`; **the two new cards**: a `question` (the flat form: text, choices, another answer typed) and a `denied` (the command, its cwd, the rationale, "approve one retry"); a `kind` the page has no card for drawn from what the request has (3.2) | An answer from the page's call to the harness and back; one answer in flight; a request gone with its start; **a form's answer stored and delivered whole; a `denied` card open while its agent is `idle` or `working`, answered once, "answered: approve one retry" at the reply to its call, `gone` with its start, and closed as "not approved in time" when the sidecar settles it at its limit, after which `team finish` and `intent done` are no longer refused for it; its texts chosen by `kind`** (5.5) | An answer's life and failures ([delivery.md](delivery.md) sections 7 and 8) and the gate answer's rows of [inputs.md](inputs.md) section 4; perf.md item 14 |
| **N2.6** | Reminders, a harness that cannot be used now (8.2), the restart message (decisions 90, 94), detection with models | Each row of runtime.md section 6 by a clock the test moves; no reminder twice; **one restart message for each start above the first that binds outside a pause, in the agent's place, and none for a first start**; the fact that a harness cannot be used set by `unusable`, kept across a reconnect and a restart of the data service (`hello.unusable`), and cleared by `usable` or by a `hello` without it (runtime.md section 6) | The idle reminders and the unusable harness of the N2 row |
| **N2.7** | The delivery cases a sidecar is in, end to end with a real sidecar and scripted Codex; measurements | Every life of [delivery.md](delivery.md) section 7 and every row of its section 8 that a sidecar is in; perf.md item 22; **the file's size with `raw`** (4.1); a sidecar's memory and idle CPU (the user asked for a lean sidecar with a budget: reported, with a budget proposed from the number) | "The case table's sidecar cells for real, with kills on disk" |

**N2.5's half in the data service is built by N4** ([page.md](page.md) 21.1, 21.3): approvals through
`inputs` (slice A2), the output reads and `head` (slice A4), on the fake harness, and the
cards on the page (slice P6). **N2.5 stays, as the acceptance of its row above with a
real Codex**, after N2.4, A2, A4 and P6: the option sets through the card, a form's
answer whole, a denied request's minute and what its end releases. It is not closed by
N4's own acceptance.

N2.1 before N2.2 (the machine service needs a sidecar to talk to); N2.3 and N2.4 after N2.2 in either
order; N2.5 and N2.6 after N2.4 (the reasons a harness cannot be used and the model list are the adapter's); N2.7 last.
N2.0 runs beside N2.1: nothing N2.1 builds waits for it.

### 14.1.1 N2.2 in full

**Merged before it**: the delivery module; `workriver-sidecar` (the core, the loop
`host::run`, the file in format 2 with its reader, the fake harness's adapter and the rig
under the feature `testing`); `agents` with the consumer, the queue and its thread,
`Agents::frame` (a frame's authentication), the tokens in `access`, and the `Runtime`
trait with the tests' implementation alone. **Not there**: `http` and `node` in the
library; a real `Runtime`; an executable that runs a sidecar; any caller of
`Agents::stop_turn` and `Agents::close` but tests.

**Built, by place.** Names of files and types are **[two-way]**.

| Where | Built | Rules it follows |
|---|---|---|
| `http` (new; [code.md](code.md) 4.3) | **One route, `GET /api/sidecar`**, on the local listener. Before the upgrade: the bearer token through `access`; unknown, ended, or not a sidecar's: refused (401), no upgrade; a read that fails: 503, no upgrade. After it: the socket and the caller go to the runtime's `attach`, one function of `agents`; the handler holds nothing | 3.1; [permissions.md](permissions.md) 7.1, the entry's half |
| `agents`: a connection (in `attach`) | Its number from one counter of the machine service (3.6). A reader: the first frame is `hello` within its bound; each frame decoded (3.2), authenticated by `Agents::frame` (S1 to S8 by the frame's kind) and put in the queue against the connection's share; a frame that does not authenticate ends the connection; the socket's end is `Disconnected`. A writer: the frames `publish` gave, through a buffer of 256; a full buffer ends the connection and `publish` answers `false`. Ping, and the silence bound | 3.1's table; runtime.md 12.1 item 4 |
| `agents`: the real `Runtime` | Made with: the data directory, the port, the login shell's PATH (2.1), the machine's tag for the marker (6.2), **the command line that starts a sidecar** (in the product, this executable and `host`, followed by `--lock-fd N <dir>`), the queue's handle, the bounds. `spawn`: 2.2 whole (the directory, `launch.json`, the child in its own session with the three variables, `sidecar.log`), and a thread that waits for the child and sends `ChildExited`. `kill` (12.1). `publish`, `hang_up`, `hang_up_all` on its connections. `observe`: 2.6's table and the look it owes with each `NotKnown` (one thread blocked on the lock of a sidecar that is not its child; its timer while a recorded harness runs, or for a young `harness.json`); **it sends no signal**: 6.5 is N2.3's. `sweep`: **it reports `Swept` with `failed` at once**; the sweep itself is N2.3's | 2.1, 2.2, 2.6; 12.1, 12.2 |
| `agents`: the consumer and its shell | "Look at this agent again" as one event from the shell's timer and from the runtime (today's `Deadline`). The launch timer: asked for when a start is first met `starting`, its event `LaunchDue {agent, generation}`; at it, a row still `starting` at that start gets `Runtime::kill`. No timer after `NotKnown`. A failed `Swept` asks for a pass again. `Launch.harness_path`. The queue's handle apart from the thread's start | 2.6, 2.7; 12.1, 12.2 |
| `node` (new; [code.md](code.md) 4.3) | Before the L1 split (for the current order see 2.1), assembly only, in this order: the data directory (2.1); `<data>/lock` (2.1); the store; **the listener, bound** (a node that cannot have its port starts nothing that could act); the queue's handle; the runtime, **made by its caller's function** from that handle (`node` has no default runtime); the store's change notice into the handle; the consumer's thread; then `http` serves on that listener (a frame that comes before the consumer takes it waits in the queue). On stop, the listener closes and the HTTP runtime shuts down (2 s timeout). The node joins the consumer's thread, then closes both writers and releases their file claims. Later writes fail with `Closed`. **No child is signalled**. What `agents` needs of modules not built (`inputs`) is its caller's too, until they exist. Its `run` returns when the consumer's thread ended (12.2) | [code.md](code.md) 4.3: no decision and no recovery logic |
| `workriver-sidecar` | **Decision 137 in the core** (4.4, 4.5): a stop is begun only while a named harness turn runs in the span, and nothing ends a begun prompt `unknown` but the harness's death and a close. **The fake harness's protocol gets one script, `late`** (below). **The fake harness's program and the role "run the sidecar's loop with the fake adapter" move from `tests/process.rs` into `testing`**, so both crates' process tests run the same two | 4.4, 4.5; 12.2 |

**How the fake harness gets in.** The runtime starts whatever command line it was made
with. The binary's process tests are one test binary with a main of its own (as the
sidecar crate's): started as `--host <dir>` it runs the sidecar's loop with the fake
adapter, as `--fake-harness` it is the fake harness (`machine_harness.path` names the test
binary), as `--daemon <data> <port>` it runs `node` until it is killed. Nothing of the
product knows the fake harness.

**Holding the window open** (decision 137). The fake harness names its turn with its
line `started`, and until that line the fake adapter has no harness turn to give the core.
Two scripts hold the time between the prompt's write and that line: `silent` (there
already: it reads the prompt and never says anything of it) and the new **`late`**: it
reads the prompt and says nothing until the file named by `FAKE_RELEASE` exists; then it
says `started` and the echo, and runs as `hold` does, until it is stopped. So a test
decides when the harness answers, and no test waits on a guess: before the release it
reads `FAKE_LOG` (the prompt was read, no `stop` line) and the delivery's row (the stop
is `waiting`). The fake adapter's `stop` writes only for a span with a harness turn, as
it does today; with the core's change it is not called otherwise.

**After N2.2.** In L1 the product starts the sidecar by
`workriver host --lock-fd N <dir>` (the L1 plan confirmed by the user, 2026-12-14).
The hidden command calls `host::run` with the adapters' table. Sections 2.2 and 2.4
use one binary. The sidecar puts its directory first on its harness child's PATH.
The machine service carries agent commands from L3 (M6).

**Also outside N2.2.** Any route but `/api/sidecar`, the page and the command line.
The tests call T15 and T16 as functions.
`inputs` (an answer arrives through the tests' own `Others`). The sweep itself,
`machine.sqlite`, the marker scan, 6.5's signals, the sweep before a recovery, the lists of processes and leftovers (N2.3): so in N2.2 **a close of a start
known dead stays not ended**, its sweep asked again at the pass's pause, and a start
above the first is spawned without a sweep before it. Every adapter of a real harness
(N2.4). Approvals through `inputs`, output reads for the page, `head` (N2.5). Reminders,
quota, the restart message (N2.6). A process of its own for each service: `main` is still
the present system's.

**Acceptance.** `crates/workriver/tests/process.rs`, unless a line says otherwise. Each
test has its own data directory and port; the sidecars are real processes started by the
real runtime; the services are `node` in the test's process, except where one is killed.
The user's requirement in the test plan started on 2026-12-14 was
“正确性测试不是不该因机器快慢而过或不过，而是无论机器快慢都应该过”
(correctness tests must pass on both fast and slow machines).
The checks for one operation share its deadline from the act that starts it, plus
3 s to read back the result. A close the sidecar handles uses 6.1 from the request
or signal, through exit. A close during launch uses the time left on that launch,
including the sweep before spawn. A failed deadline read or a kill the machine
cannot make now gets the consumer's pause before the next try.

The user's sweep counts from the order. For an identified sidecar holding the
lock, 6.4 gives it `young` plus 1 s to let go, then up to 3 s after KILL (V10).
When other entries follow, add the set's TERM and KILL waits (2 s and 3 s).
For the set alone and for a marker sweep only those last two waits apply.
The close's own sweep can start at the close of a dead agent, the release of
a held sweep (W5, W6), completion of the user's sweep (U1, U2) or the harness's
exit (U4). W5 and V7 count the pause before a second ask from the first failed
`Swept`. In S2, V7 and W6 the first pass after a panic shares the restart's
deadline from the panic, including W6's second ask.
In V8, once the test removes the trigger refusing the launch record, the
next pass can take the longest retry pause. It doubles from `pass_again`
up to `MOST_PAUSE` (30 s). The launch clock starts at acceptance.
N1, V4, K4 and L3 read the time of the launch from the other daemon's
record. The same deadline covers the holds before spawn and survives
the daemon's death. In K4 the harness goes down first. Allow one close
from the test's request for it to go down.

In U1 the signal list for `far` checks order only. It exits on TERM even if
the sweep skips the wait before KILL. The spawner needs time after TERM
to write its two children. Reading its file at once after `Swept` checks
that wait. U2 also requires the file when the sweep ends.
W7 holds the sweep just after TERM. Count to the hold from the close or
the recorded launch, then allow the TERM interval from the hold for the
file. The test kills the daemon before the sweep can finish.

The manager kept the real connection timers. A2 allows 10 s for the first
frame after upgrade. In C2, K1x and K3 the lower limit is 45 s from the
last authenticated frame the test can see on that connection. A ping or
pong can only move the cut later. Allow 45 s plus read-back from the
freeze or a later frame already in flight. Write-out has its own bound
(3.1). The first look that finds a surviving
harness starts the grace of 6.5. After its exit allow one look interval (2.6).
An open socket and even an authenticated `hello` can precede the binding. To
check a binding the test waits for the first `give` on that agent's latest
authenticated connection. The consumer sends it after accepting the `hello`.
After a lost connection, count from the return of `Case::again`, the hang-up or the
thaw through that binding. The longest retry pause is 5 s plus at most a
quarter in jitter. These cases have no authorization refusal.

When a sidecar crashes, its harness must exit on the end of its input.
With the daemon running, check from the crash, allowing the grace
of 6.5 and one look interval. The table must show
that the daemon sent the harness no signal.

For the link tests the manager required one allowance for the surviving
roles to reconnect. Count from restoring the link or reopening the data
service. Allow the link client's longest retry pause (30 s), then the
sidecar's longest pause (5 s plus a quarter for jitter) and 3 s for
read-back. Check the first `give` on each new connection before waiting
for a turn or a close. A new generation on a restarted machine has its
own launch. For the replacement link binding alone, allow 30 s and 3 s
for read-back from the hang-up.

The manager required one wait for a fact in the process and link tests.
Each call names its end. Even a successful read fails if it returns late.
The manager chose the absolute launch deadline on the machine's boot
clock, plus read-back. A late first read gets no fresh allowance. S1 uses
the earliest deadline recorded for the eight starts in its pass. In V8
the test reads the missing record again after the former deadline. With
the record kept, it checks the zero read and the attempt to kill by the
recorded deadline plus read-back, and that the attempt was not early.
In both cases the child is still held. The manager counts its coming up
from release, after the record was lost or the kill refused.
Only the whole case's guard applies to these steps:

- The test daemon becoming ready, a claim and the first read or recording of
  the launch time. Before the machine accepts the launch it has no clock.
  V8 holds the ask itself. V7 can refuse the record before the first failure.
- A work pass, gate, notice, delivery result, turn, stop or replay of the file.
  Each waits for input or a report with no limit on the work it takes. The
  post or order itself writes the delivery row in its transaction. Read it
  at once.
- A first look on restart or after a crash, a child's exit or a lock's release
  wakes the consumer by an event. A full buffer drops its line directly,
  without a timer.
- Test actions such as a harness script, a crash or stop file, filling a
  queue, holding a list read, provoking a panic or setting the manager's row.
  The test controls when they happen.
- A sweep returning a recorded outcome (W4, W6 after the second ask, W7,
  U4's interrupted order), or a worker released after cancellation, expiry
  or supersession (V5, V5b, V8, V9). No new timed operation starts.

A hold lasts until release while the case lives. For each local case a separate
owner keeps the temporary directory. Before doing any work, each fixture with
the register in its environment creates a file named by its pid and start time.
When the case exits, the owner closes registration by renaming the directory,
sends KILL to each live registered fixture after rechecking its identity and
waits up to 3 s for their exit. It removes the temporary directory even on
timeout and reports any survivors. A successful case that left a live fixture
for its owner to end fails.

If both owner and case die, the temporary directory remains. Hosts and test
daemons watch the case's pid and start time even during a hold. A host's exit
closes its pipe to the fake harness. Before exec, N1's worker checks a record
lock held by the case, so killing the daemon alone leaves the worker held.
N1's other child checks that the case is still its parent. Fixtures unable
to run these checks (for example, stopped processes), helpers without a case
watch and harnesses that ignore EOF can survive without the owner.

The default set and `--link all` run serially unless given a positive
`PROCESS_JOBS` count. On a Mac on 2026-12-17 they took 29 min 20 s together
serially and 9 min 11 s with four. The elapsed-time checks stay serial.

On a quiet machine run `cargo test --locked -p workriver --test process -- --ignored`
for the elapsed-time checks. The manager chose V8's restart with its record
kept to check the full 120 s on the real clock. V5 and V10 keep their limits
on reporting expiry after the clock moves. Y3 and Z3 require the cut within
3 s and 2.6 s respectively.
On every run Y3 and Z3 wait up to 5 s from `hang_up` for the row to become `lost`.
That allows the 2 s specified in 3.1 plus 3 s to read back the result. Both cases
check that the writer's timeout is set to 2 s, that the writer reported the timeout
for that connection and that the cut was not early. In Z3 the read is still held
at that point.
The manager required each launch to have its full time for preparation.
For example, W5 first sees two failed sweeps and V10 sees the sweep put
aside for the lock. Only then may the test advance the boot clock for that
agent and generation under `stand-in`. It moves the queue's existing timer
by the same amount and wakes the queue. The timer fires on its own after
the remaining interval. The consumer, the check before a kill and the
last check before spawn see the same clock. The record stays unchanged.
Read back by the recorded time less the advance plus 3 s.

On restart the new daemon first reads the original deadline. When V8
removes the record, the read must find no time. The test crosses the old
deadline on the reference clock alone and checks that no timer was set.
In V8 the ask held after the claim gets
the full launch time. The recorded deadline less that time must fall between the
machine clock readings at release and at the first attempt to take the lock, before
the spawn. The worker must still come up. On restart L3 and V8 compare the original
boot and deadline with the record and check the remaining time against the boot clock
on either side of the read. A first read after expiry must already return zero.

| # | The test | Holds |
|---|---|---|
| R1 | **The data service's process killed (SIGKILL) while a turn runs**, a data service started on that directory and port | The sidecar and the harness are the same processes; the row never was `stopped` and its start number is the same; the harness read the prompt once; the delivery is in the state it had |
| R2 | As R1, and the turn ends while no data service runs | After the start, `turn_ended` and what followed are applied once from `events {after}`: one end for the turn, one system message at most, the position at the file's head; a second restart with nothing new applies nothing |
| R1m | **The machine service's process killed (SIGKILL) while a turn runs**, with a command of its agent kept, a machine service started on that directory and port | Every sidecar of before is ended by KILL at the start, before the WebSocket opens, and its harness goes with it; the data service records each death once, by the new start's identity ([services.md](services.md) 5.3); what was begun is stated `unknown` by the new start ([delivery.md](delivery.md) R7); each agent that may be started is started once, after the sweep before its spawn, with a new session if the old one was created here and no prompt result proves input (the worker in `M-KWork`), otherwise with a request to resume it (5.1); the kept command is applied once (L3). `M-KWork` uses the running turn of A5. It counts a worker's death at the direct claim of its next start and the manager's and teamlead's at their transitions to `stopped`. It checks the three old process pairs, ended tokens, session ids and actual starts |
| R3 | A second machine service on the directory of a running one | It says so and exits; the first is untouched |
| C1 | **Every connection cut, no process killed** (`hang_up_all`) | Each sidecar says `hello` again; no row becomes `stopped`; no start is claimed; nothing is written to a harness twice |
| C2 | The sidecar's loop frozen past the silence bound, then released | The machine service ends the connection. The row is `lost`, never `stopped`. After release the sidecar binds again and the row takes its `hello`'s state |
| K1 | **A sidecar killed (SIGKILL) while a turn runs**, of an agent workriver recovers | The harness goes with it; the child's exit brings the observation; the row is `stopped`; start 2 is spawned once and tries to resume the session unless it is fresh (5.1), in which case it starts a new one; it states what start 1 had begun as `unknown` and writes it no second time, and a message that was to do is written ([delivery.md](delivery.md) R5, R7) |
| K2 | A worker's sidecar killed; its teamlead's resume | The same order; no start is claimed before the resume |
| K3 | The data service restarted while a sidecar lives; that sidecar killed later | The machine service still holds the child: its exit brings the look; `lost` becomes `stopped` by itself, with no timer |
| K4 | **Real files**: with no data service running, a harness that exits before it is up; the sidecar writes `stopped` and exits; the data service starts | The row was `starting` with no close: the death is recorded once; the launch fails once, and no second start is claimed for it |
| B1 | **Both**: the data service killed, then the sidecar killed, then a data service started | As K1 from the connection's first look: `Dead` by the free lock and the harness that is gone |
| B1m | The machine service killed, then the sidecar killed, then a machine service started | Its start finds no sidecar of before to end; the death is recorded once by the new start's identity; then as K1 |
| B2 | The sidecar killed, and the data service killed before it handled the exit; a data service started | The same end as B1 |
| S1 | **A pass that orders eight starts**, the first ones' `hello` already in the queue when it ends | Eight children, one per start; each binds; no launch fails; no second start |
| S2 | An agent looked at again while its sidecar has not yet taken its lock (the role waits before it does) | `NotKnown` without looking, since the runtime holds the child: no launch fails, nothing is claimed |
| L1 | **A sidecar that never says `hello`** | At the launch deadline the runtime kills that child; its exit and the observation fail the launch with a reason; nothing of it runs |
| L2 | A sidecar that says `hello` and whose harness never comes up | The same; the harness is gone with its pipes |
| L3 | A row found `starting` at the data service's start, its sidecar alive and silent | The deadline is the recorded one; at it the machine service, which still holds the child, ends it (2.7); its exit and the observation fail the launch once |
| L4 | A close accepted while `starting`, and the sidecar never connects | At the deadline the start is known dead and the close is carried out by the machine service ([delivery.md](delivery.md) R8); **the sweep is asked, reports that it failed, and is asked again at the pause, never two at once**; nothing starts the agent meanwhile |
| A1 | `/api/sidecar` with no token, an unknown one, an ended one, an agent's | Refused before the upgrade |
| A2 | A first frame that is not `hello`; none within the bound; a `hello` that names another agent; a frame over the size bound; a frame after its token was ended | Closed and nothing bound, for the first two and the fourth; the binding is the token's agent, for the third; the connection ended, for the last |
| A3 | More frames than the buffer holds to a sidecar that reads nothing | That connection is ended and `publish` answers `false`; another agent's frames go on |
| A4 | The thread of the consumer ended by a panic in the runtime's `hang_up_all` (`tests/node`, a runtime of the test) | `node`'s `run` returns the error |

The delivery cases of this slice (each kind end to end, a stop before its turn is named,
a close while `starting`) are written from [delivery.md](delivery.md) sections 7 and 8
when the new piece is planned ([services.md](services.md) section 11.3).

### 14.1.2 N2.3 in full

**This section is the plan to implement**: four reviews have gone over it, and what the
last one left is written in. An implementer builds the commits below in their order and
holds each test; where the text of sections 2 to 9 and this plan seem to differ, the
sections are the rule and the difference is reported, not resolved by a guess.

**The slice is built from 6.0's two rules.** Rule A says which process may be signalled;
rule B says who may signal it and when. Each commit below builds a part of one of them,
and each test holds one consequence.

**Merged before it**: N2.2 as 14.1.1 says. Of this slice's matter, already there: the
sidecar ends the harness's group by a signal to the group (6.1 steps 1, 2, 4, 8; 2.8)
and takes a signal as a close by hand; a `tool` row keeps `pid`, `start`, `sid`; the sidecar takes its lock itself, after it was
started; the consumer keeps the launch's timer and the set of sweeps it started, starts a
dead start's marker sweep and applies its `Swept`; every path that learns of a death
goes through one function (runtime.md 12.4), and this slice adds no path beside it. **Not there**: steps 3, 6 and 7 of 6.1; any read of an environment in
the two new crates; `machine.sqlite`; a sweep that does anything; 6.5's signals; the
sweep before a spawn; the process list; a boot in any identity.

**Taken out by this slice**, each because a rule makes it unnecessary:

| Gone | Why it is not needed |
|---|---|
| The sidecar's own taking of the lock after its start, and its 2 s of retries | It is born holding it (6.0, B1) |
| "A spawn under way" and "the child it holds" as reasons for `NotKnown` without a look | The lock is held from before the spawn, so the look says it |
| The consumer's set of the sweeps it started | One execution per action id is the runtime's (B4) |
| The consumer's launch timer as the keeper of the deadline, and the deadline "set again" for a row found `starting` | The deadline is recorded with the launch's action (B8) |
| "A start above the first" as a case | Every spawn has the sweep before it (B3; decision 144) |
| Any signal to a process group | A5 |
| The send by number where no pid descriptor is to be had | A3 |
| A `tool` row's `pid`, `start` and `sid`, and the reads that write them | Which processes a dead start left is not judged from the rows it wrote in the agent's file (6.4). `harness.json` and `launch.json` are records of processes and are read as before; nothing else reads them |

**Built, commit by commit.** Each leaves `cargo test --workspace` green on macOS. Names
of files, types and functions are **[two-way]**. A commit corrects the sentences of this
file that it makes untrue, runtime.md 12.8's table of orders, and the header of the
runtime's file.

| # | Where | Built | Rule |
|---|---|---|---|
| 1 | `agents/sidecars.rs` becomes `agents/sidecars/` | **A move, no behaviour.** `mod.rs`: the settings, the bounds, the type, `Runtime` for it. `connection.rs`: a connection from its upgrade to its end, `publish`, the hang-ups. `files.rs`: what is opened, removed and renamed inside an instance directory, `launch.json`, `sidecar.log`. The login shell's PATH (two functions) moves to `node.rs`. **One private-directory function in `workriver-sidecar`, with two entries, and each caller keeps the policy it has today**: `check` is the data directory's (made 700 when missing; one that is there is used when it is a directory of this account with no group or other bit, whatever the owner's bits, and refused otherwise, before the lock or the store is touched); `repair` is the instance directory's (made, or set to 700 through its handle). No test changes but an import's path; one is added for an owner-only directory that is not 700 (accepted) beside the 755 one (refused) | 2.1, 2.2 |
| 2 | `workriver-sidecar`, `process` | **Rule A's reads and its one send.** The wait for a held child, one function (macOS reports a stop to a wait that asked for exits only: the report is taken by a wait that asks for no exit; the function says whether the child exited and is still held, or was reaped by that second wait, and the runtime's exit watcher calls it under the lock it has). **The boot** (A3), from the system's own source on each, a failed read an error and never a value. The table: every process of this account as (pid, start, parent, group, session), a session's start read again after `getsid`, and of every other account's process the system shows its (pid, start, parent) alone, for the walks of A2 (macOS `KERN_PROC_ALL`; Linux `/proc/<pid>/stat`; a row the system does not show is left out, never a failure of the whole); the named variables of one process from one read of its environment, values only from a complete, unambiguous read (A4); **whether a process holds a descriptor of a given file** (the same device and file: macOS by the system's list of a process's descriptors, through `libproc`, which this crate already uses; Linux by `/proc/<pid>/fd`; a list that cannot be read is no answer. Today this exists only as a helper of the machine service's process tests, `holds_file`, which on macOS runs `lsof`: the product's read is built here and that helper is replaced by it); behind one trait, with the real table and, under `testing`, one a test scripts and whose sends it can read. **The send**: one function, the only place of both crates that signals a process, the held child included, in one order at every moment, and only to an entry of a set: never its own pid; the machine service's identity read again, the one the set's read named; the held leader's lock, had from there to the signal, so that its pid ties anything only while it is held; the hold (Linux: the pid descriptor); for a process an environment admitted, that environment read again by the same standard, and for no other; and last, adjacent to the signal, its row: its identity, its account, its own session where a session tied it, or for the held child whether it is still held, under the lock every reap takes; on Linux through a pid descriptor or not at all. **The set**: entries of (identity, tie), built from one read of the table with A2's drop of the machine service and what stands under it in that read, signalled one by one, giving the three lists and `incomplete`. Carried from the present system's `common/process.rs` by copy (it keeps its own until the cutover), without its send by number. The start time stays in the unit the merged code writes (4.3) | A2 to A5 |
| 3 | `workriver-sidecar`: `launch`, `host`; `node.rs` | **What is written down carries its proof.** `harness.json` and the `launch` row gain `boot`. **The machine service writes its identity into `<data>/lock`** (2.1); the development entry's one removal of every `WORKRIVER_*` from its environment, before any thread, is the only one | A1, A2 |
| 4 | `agents/sidecars/`, `workriver-sidecar`: `host/lock.rs` | **Born holding the lock** (B1): `spawn` takes the lock (or has it, commit 7), writes `launch.json`, and the child inherits that one descriptor beside its standard streams; the machine service's copy is closed after the start. The descriptor is marked to close at an exec from its opening, cleared in that child only, and closed in the machine service without an unlock. The sidecar checks that the descriptor is its directory's lock, locks it with the call it has, marks it again, **writes its identity into the lock's file**, and retries nothing. The two rows of `observe` that answered without a look go; the look says whether the lock's file names a live sidecar. **The merged test of a sidecar that gets the lock at a retry is replaced** by N1 and by the direct refusal of a second sidecar, which stays | B1; 2.2, 2.3, 2.6 |
| 5 | `workriver-sidecar`: `adapter`, `core`, `host/tied.rs`, `host/ending.rs`, `testing` | **One path for every close**: the core asks for the end whatever became of the harness (never started, running, exited and held, reaped), and the host takes the snapshot with the ties that are certain then (6.1 step 3) and the machine service's identity. The ending machine holds the set and signals it at its two moments, one process a signal, with a new scan for the marker at each; **no call signals a group any more**, in 2.8 and in a failed start as well. The outcome is the set's three lists and `incomplete`. The fake harness: the script `spawn` (below); **a resumed session is reported as the session it was asked to resume** (it reported a new one made from its pid) | A1, A2, A5; 6.1 |
| 6 | `agents`: `sidecars/processes.rs`, one read in `mod.rs` | `Runtime::processes()`: one read of the table: every process whose marker has this directory's tag. `Agents::processes()` groups by 6.3. **An entry is what a sweep will need of it**: pid, start, boot, the marker as `name=value`, its agent, whether the lock's file names it as the sidecar, and the fence, read as one fact (6.3); as what it is listed is the page's grouping beside it. The harness a dead sidecar left is an entry by `harness.json`. The runtime is made with one more function, (harness, version, session) to (variable, value) (the version since N2.4's commit 3): the adapters' table in the product (empty until N2.4), the fake's in the tests | 6.3; A4; B5 |
| 7 | `agents`: `sidecars/hand.rs`, `sweep.rs`, `record.rs`; `runtime.rs`; `consumer.rs`; two reads in the sidecar crate's reader | **The hand** (rule B): per agent, the one place the machine service takes the lock, inside a turn (an execution's or a reader's), the lock's one waiter (which lets the lock go at once and wakes those put aside), the executions in their turn. **The sweep** for `Processes`, `Marker` and `Before`: registered as running by the function that owns its one `Swept` (a guard that reports `failed` if it is dropped without an end: a thread that could not be started, an error, a panic); the record `accepted` (the target it was first asked with, found by its id alone and read before the request, which only makes a record that is not there; with the launch's deadline, for `Before`), `possibly_issued` written once before the first signal with the outcome the action has if it is never heard of again, `done`; for a launch also `may_have_run`, written after `launch.json` and before the child; a record found `possibly_issued` with no worker running is `done` with that outcome, nothing sent. An execution put aside for the lock holds neither the lock nor the turn. TERM, up to 2 s, KILL, up to 3 s. `record.rs` is `<data>/agents/machine.sqlite`, the sidecar crate's `action` table by its schema text, with the agent, the deadline and the mark beside what that table has. The sequence for a start that does not answer (6.4). After `Before` the runtime keeps the lock, answers `Observed::NotStarted`, and `spawn` uses it: a spawn only with the lock kept since that sweep (B3), so its end lets go only the turn that lock held; an interrupted `Before` keeps no lock and starts no spawn, as a superseded one. Under X25 the consumer checks the row, a close and the team when it issues the tokens, then orders the start. The machine carries out `Before` and `spawn` together, refuses a launch past its deadline and reports the time left for the consumer's timer. **14.1.1's L4 counts the asks of `Marker` alone** (it counted every sweep call, and `Before` is one now) | B2 to B8; section 9; 2.7 |
| 8 | `agents/sidecars/mod.rs` (`observe`) | 6.5, under the lock and through commit 2's send; the two times join the runtime's bounds | 6.5; A1, A3; B1, B5 |

**What is real, what is fake.** Real: every process, signal and kernel read; the sidecar
as a process; the runtime, the consumer and `node`; both files; the lock. Fake: the
harness and its adapter. No Codex runs: what was measured of Codex is reproduced as
shapes of processes the fake harness starts. A test may give the runtime a table that
holds a worker at a named point, refuses one send, cannot be listed, or gives another
boot; the choice of what to signal is always the product's.

**Whose each cell of 14.1's row is.** The slice proves the machine's half and no more:

| Cell | Here | Elsewhere |
|---|---|---|
| The agent stays ended after the user's force-end (decision 95) | The row is `closed` and nothing claims a start (U1, U2) | The start button: the page (N4) |
| The user's sweep | The runtime's execution, called by the test with entries as `Agents::processes()` gave them (U1 to U4). **What an entry and a receipt hold is fixed here** (6.3; inputs.md 2.4), so that the order can carry it | The order, its authorization and its receipt end to end: `inputs`' slice |
| A stop's, a close's and a sweep's cases ([delivery.md](delivery.md) sections 7 and 8; [inputs.md](inputs.md) section 4) | What the runtime and the rows do in each | Each case end to end from the user's entry: `inputs`' slice, and N2.7 with a real sidecar |
| The lists on the machine page and on an agent's line | `Agents::processes()` (G1); the `unverifiable` and `incomplete` of the last outcome, in `agent.close_outcome` and the sweep's record | The page (N4) |

**The script `spawn`.** The fake harness reads shapes, one a line, from the file named by
`FAKE_SPAWN`, starts each, writes shape, pid and start to the file named by
`FAKE_SPAWNED` (the test's guard ends them by it), then runs as `hold`. A started process
is the tests' binary in a role that only waits, unless the shape says otherwise. **A test
reads each shape's relation to the harness (parent, group, session, what its marker read
gives) before it acts, and fails on a shape that is not what it says.**

Each shape has a stop channel (the stop file, or on macOS the FIFO beside it for
`/bin/sh`). Each line it writes carries the start its creator read while it held
the process. **The shapes guard inside the case ends nothing by a number.** It
uses a handle for processes it holds and the stop channels for the rest. The fake
harness and the member of its group watch a stop file of their own. The guard
checks that every recorded identity is gone and fails the test if a read fails.

| Shape | Is |
|---|---|
| `child` | A child in the harness's session and group, the marker inherited |
| `own` | A child that leads a session of its own and whose environment cannot be read, with one process under it, started before the child became unreadable. macOS: `/bin/sh` after a fork, waiting for a line of the stop channel's FIFO. Linux: the role made not dumpable |
| `quiet` | As `own`, but it stays in the harness's session and leaves only its group |
| `session` | A child that called `setsid`, the marker inherited |
| `far` | `setsid`, then forked twice: parent 1, the marker inherited |
| `other` | A child **that stays in the harness's group** with a marker of another start (this agent and start number, another directory's tag), and under it one process **started with the marker removed and one unrelated variable**: the agent's by the tree all the same |
| `both` | As `far`, with a marker of another start in place of this one's: once another agent of this directory, once another directory's tag |
| `command` | A child that leads its own session with an unreadable environment. Under it: one process with no marker that ignores TERM; one that shows another agent's marker of this directory; one that shows another directory's tag (all three in the command's session, which ties them) |
| `daemon` | A process under the harness, in its session, with no marker, whose identity the test writes into the data directory's `lock`; one process under it |
| `foreign` | A stand-in for a machine service of another data directory under the harness: it removes the marker, names itself in its own `lock`; under it `fsidecar`, under that `fharness`, under that a `child`, each with the other directory's tag |

**Acceptance.** "Pure": on a scripted table, any system. "Sidecar":
`crates/workriver-sidecar/tests/process.rs`. "Machine service":
`crates/workriver/tests/process.rs`. 14.1.1's rules hold. **Both process test files and
commit 2's unit tests run on Linux as well as macOS** before the slice is delivered; a
Linux run in which the reader may read every process (root) does not count for the cells
that need a refusal, and each such test asserts the refusal first. A test that says a
process was not signalled reads the table's sends or sees the process alive afterwards,
never only a list.

| # | Where | The test | Holds |
|---|---|---|---|
| P1 | Unit, both | Commit 2's calls on real children: the table's row of a child, after `setsid`, after two forks; of one variable: there; **not there in an environment that has one unrelated variable**; not shown (macOS `/bin/sleep`; Linux a live child made not dumpable, the refusal asserted first); **started with no environment at all** (Linux: not shown; macOS: a complete read with nothing in it); of a process that went. A child stopped and continued; an exited child held, then reaped. **The boot**: read twice gives the same; it is not the boot time. **The records**: a macOS record cut after its arguments, cut inside its environment, or ending right after a variable shows nothing; one with the environment's end shows it, an empty first argument included; Linux `stat` with any bytes in the name, `Z` with one thread and with two, `X`; **a child whose environment names one variable twice with two values** (made so by `execve`) | A value only from a complete read; "nothing in it" is not "not there"; a stop is no exit; held and reaped are told apart; two values of one name are none |
| P2 | Pure | The send and the set: the acting process carries the marker looked for, beside one that may be signalled; the machine service's identity among the candidates, by each tie; an identity that names another start at the read before the signal; Linux with no pid descriptor; one that survives KILL; one gone; the same pid and start under another boot; the same boot with the calendar moved (the boot time differs, the boot does not); **the boot's read fails**; the machine service's identity cannot be read; **a candidate whose parent is not in the listing, or whose parent row started after it, at the scan and at a later moment's; the machine service as pid 1 with a direct child carrying our marker, and a pid 1 that is not the machine service; a child of the harness and a member of its session born after the snapshot; a machine service read that takes the close's time, and one that hangs** | The unknown candidates are `unverifiable` with why and get nothing, the held child alone is signalled; the machine service as pid 1 keeps its child out, the other pid 1 is the root; the ones born after the snapshot are taken by their tie at the rescan, no environment read, and signalled; the slow read starts no hold; the hung one costs its share and no more, only the held child is signalled, the outcome `incomplete`. The acting process and the machine service are in no set and no send reaches them; the other is signalled once a moment; `unverifiable` and no send for the third and the fourth; `alive`; `ended`; another boot names nothing; the moved calendar changes nothing; with no boot nothing compares and nothing is sent; with no machine service identity only a held child is signalled, the rest `unverifiable`, the outcome `incomplete` |
| P3 | Unit, Linux and macOS | `harness.json` and a `launch` row written by the writer; a start time as the merged code writes it, read back equal for a live process (Linux: with the system's tick rate); a record written before this slice (no `boot`) | They agree in fields and unit; the old record ties nothing |
| T1 | Sidecar | `own`, a close | Both processes ended, in `ended` with an empty marker; before the close the test shows that neither has a marker read or the harness's session |
| T2 | Sidecar | `other` and `child`, a close | `other`, the unmarked process under it and `child` are ended, by the tree, whatever `other`'s marker says (decision 154). Pure: a process the tree or a session ties, with an environment unreadable, empty, or changing between reads, is ended with **no read of any environment** (the scripted table's reads counted); no send but to single processes |
| T3 | Sidecar | A process nothing structural ties that carries another start's marker of ours; a close | It is not signalled or listed. Pure: a process nothing structural ties whose read is not complete (withheld, cut, ambiguous, failed) is not admitted and not listed; one admitted whose read is not complete at a send is `unverifiable` and gets nothing |
| T4 | Sidecar | **The harness reaped before the close**: `session`, `far` and `quiet`; the harness ends by itself; the test waits for the `stopped` row; the endpoint gives the close at the `hello`, before `events` | Before the close: each one's marker read directly, and `quiet` in the harness's former session. After: `session` and `far` ended, each by its marker alone; `quiet` alive and in no list |
| T5 | Sidecar | A close with no harness started, as the control of T4 | No harness was started; the same close path gives an empty outcome |
| T6 | Sidecar | A close while the leader has exited and is held (a group member that ignores TERM keeps the end open), with `quiet` (in the session, outside the group, no marker) and a process of the test's own whose parent is the dead leader's former child | `quiet` is ended, by the session alone; the other is not signalled: the parent ties nothing then |
| T7 | Machine service | TERM to the sidecar of a running agent, no close given | The harness, identified before, is gone; the row is `closed`, by workriver |
| T9 | Sidecar | **This directory's machine service under the harness**: `daemon`, a close; once more with the data directory's `lock` unreadable, and once with it cut short. **And a machine service of another directory under the harness**: `foreign` | The named process and the one under it live, in no list, though parent and session each reach them; the rest of the set is ended. Unreadable or cut short: only the harness is signalled, the others are `unverifiable`, the outcome `incomplete`. **The other directory's machine service is ended by the close together with its sidecar, its harness and what they started** (decision 154). Pure: the machine service named at the scan and another one named at a send: nothing but the held child is sent to |
| G1 | Machine service | The list: `far` of a running agent; again when it is `stopped`; `both` in its two forms | Running: the agent's. `stopped`: a leftover. `both` with another local agent's marker: once, under that agent. With another directory's tag: not listed. Each entry has as what, its boot and its fence |
| N1 | Machine service | **Born holding the lock.** With barriers the test holds: (a) the child after its fork and before its exec, the machine service's process killed, a machine service started, the child released; (b) an independent attempt on the lock at each point where the gap was (after `launch.json`, after the fork, before the sidecar's first instruction); (c) another child of the machine service held between its fork and its exec while the sidecar is killed; (d) another child of the machine service that has made its exec and lives on | (a) a machine service started while the child is held finds `<data>/lock` held by the child's copy and exits (2.2), claiming and replacing nothing; started again after the release, **the child does not bind**: its start's death is recorded in the unit of the new identity ([services.md](services.md) 5.3), it is ended as a sidecar of before (2.1) or its `hello` is refused (3.2), and whether the agent is started is X1, X10, X12's. No second process takes the agent's lock. (b) every attempt is refused. (c) the lock is held and the look says "held, by nothing identified"; released, it is free. (d) the lock is free as soon as the sidecar is gone. In all: free after the last intended holder's exit |
| W1 | Machine service | 14.1.1's L4, as it now ends | One sweep; the row `closed`; the close `effect` |
| W2 | Machine service | A worker with `far`, `command` and `both` in its two forms; its sidecar killed; its teamlead's close | `far` is ended by its exact marker; `command` and the three under it get no send (no tie reaches them once the harness is gone, 6.4); both `both` live and got no send; `machine.sqlite` holds the action `done` |
| W3 | Pure | **What is read again on the candidate**: a member of the harness's session that called `setsid` after it was taken; one taken by its marker whose new image shows none | No send to either, each `unverifiable` with which |
| W4 | Machine service | W2's action asked again, a new process of that marker started between | The recorded outcome; no send |
| W5 | Machine service | Three failures, each alone: the worker's thread cannot be started; a panic inside it; a table that cannot be listed | Each: exactly one `Swept`, `failed`; the action's record has no `done`; no row changes; one retry after the pause; never two workers of the action. **For `Before` as well**: with the table unreadable no spawn is made; it is asked again; at the deadline the launch fails |
| W6 | Machine service | **A worker held between `possibly_issued` and `done`, and the consumer started again** (a panic made by the test). Then the same with the worker ended and its `Swept` lost with the queue | The new consumer asks for the action and no second worker starts. Released: one outcome, applied once. In the second: the recorded outcome is given and applied |
| W7 | Machine service | **The machine service's process killed after the first TERM of a sweep and before `done`**; a process that ignores TERM in the set; a new process of that marker started before the machine service comes back. (a) The marker sweep of a close; (b) the sweep before start 2 | **Nothing is sent under that action after the restart.** Its outcome is the one written beside the mark: the survivor `unverifiable`, "interrupted", and `incomplete` says "interrupted". (a) The row closes; one record, `done`; the survivor, the new process and a child the survivor started at its TERM with the marker are leftovers in the list; one with no marker is not found, as stated. (b) The next start is claimed; its sweep, reading the machine afresh, ends the survivor (TERM, KILL) and the new process; one with no marker is not found |
| W8 | Machine service | **The machine service started by the user with an agent's marker in its environment**, and it starts a process of the test's (through the PATH read's shell) | That process shows no `WORKRIVER_*` variable: the development entry's one removal takes them all. The machine service's own, read by the table, still shows what it was started with: the machine service is left out by its identity (T9, P2), never by an environment |
| V1 | Machine service | A manager with `far`, `command`, and `both` in its two forms; its sidecar killed | The sweep is asked before start 2's spawn; `far` is gone when the spawn is made; `command` and what is under it, and both `both`, live and got no send; **start 2 reports the session of start 1** (asserted) |
| V2 | Machine service | As V1, the table refusing every send to `far` | Start 2 is spawned all the same. `far` is a leftover, by start 1's exact marker |
| V3 | Machine service | Start 2 of V1 starts a `far`; the data service is restarted; then the user's sweep of a leftover start 1 left (by its exact marker) | **Two assertions**: no automatic sweep is asked for the agent after the restart (the runtime's actions); the user's sweep is carried out, sends to that one leftover and to nothing of start 2 |
| V4 | Machine service | **The fence, and the mark, at each point a machine service can stop.** The machine service's process killed: while the sweep before start 2 is held; after start 2's `launch.json` is renamed and before its record is marked; after the mark and before the fork; and, for a first start, before any `launch.json`. A machine service started. Controls: `launch.json` removed while a marked record of a start that runs is there; removed where no record is marked | Each time the lock is free and the next start is claimed, and no child of the stopped start exists. Start 2 is not marked in the first two (never ran: complete), and marked in the third (looked for by its marker). What start 1 left is gone before the spawn. First control: the fence cannot be read, `failed`, nothing sent and no entry of that start treated as an old one's; second: 0 |
| V5 | Machine service | **A worker held, then released after a later start of the same agent.** The sweep before start 2 is held before it takes the lock. The launch deadline passes. The user starts the agent again. Start 3 comes up and starts a `far` and a `second`. The old worker is released while start 3 lives. Once more with a close accepted in place of the new start, in both orders of the close and the release | The launch of start 2 fails once, on time, while its worker is still held. Told off by O2 at the deadline and released while start 3 lives, start 2's execution ends `superseded` at once, without waiting for the lock. Nothing is sent, its `Swept` changes no row and starts nothing, start 3's process lives and the spawn count stays the same. V5b checks the fence under the lock when no O2 told the launch off. With the close: the row is `closed` |
| V6 | Machine service | 14.1.1's K2, with a `far` | The teamlead's resume waits for the same sweep; `far` is gone at the spawn |
| V7 | Machine service | **The claim keeps its owner**: a look while the machine holds the result of `Before` before the spawn; a look after a `Swept` that failed, before its retry; the consumer started again while the sweep runs; the sweep before a spawn whose record could not be written | In each the answer is `NotStarted`, no start is claimed and the start is spawned once |
| V8 | Machine service | **The deadline is a time kept with the launch**: `Before` held until after the deadline and before the timer, then in another run the spawn held at its last step until after the deadline; the machine service restarted with a recorded deadline, its KILL of the sidecars of before refused by the table, with the sidecar alive and not up | No spawn in the first two; the launch fails. In the third the deadline is the recorded one, not a new one: it has passed when the record says so, the page's line follows, and nothing is killed that the machine service does not hold. And: the first ask held after the claim commits (no deadline while held, the clock starts at acceptance); the timer fired while the recorded clock says not yet (it is armed again, nothing fails); the restart with the sidecar alive and silent and `machine.sqlite` removed (no record is made, no time kept and no launch timer armed, the launch is not failed, its late "up" completes it, and the sweep before the next start looks for it by its marker); the first read of the deadline failed while the record could not be written, then the record written (the launch is met once a time is read and fails at that deadline) |
| V9 | Machine service | **A start after a recorded close** (decision 144): a worker closed with `far` left `alive` (the table refusing its send); then the agent started again, once with the refusal lifted and once with it kept | Lifted: the sweep before the new start names the closed one and `far` is gone at the spawn. Kept: the spawn is made, `far` is a leftover |
| V10 | Machine service | **A sidecar that said `stopped` and has not exited** (held by the test before its exit), a `far` of its start alive; the recovery is asked | The sweep is put aside while the lock is held and nothing is spawned; at the sidecar's exit it runs, `far` is gone, then the spawn. Its record is not `done` before the exit. Under 2.7 and X25, while it is put aside, the close is accepted at once and the user's force-end of the old sidecar is not blocked. When the lock is freed before the deadline, Before ends `far` and records it in the outcome of start 2. The machine spawns the second sidecar once. Its first `give` carries the close. It starts no harness and writes no prompt. The close is accounted for once, the row ends `closed` and there is no third spawn. In a separate run the look answers `NotStarted` while the lock is held and the deadline fails the launch on time, without a spawn. |
| U1 | Machine service | A manager's sidecar stopped (SIGSTOP) past the silence bound, **the machine service restarted with its KILL of the sidecars of before refused by the table (no child handle; 2.1)**, the harness and a `far` showing the same marker as the sidecar; a close accepted; the list read; the user's sweep of it. Controls, each made **after the list was read**: the sidecar's entry left out of the order; the lock's file rewritten to name a process that is gone; rewritten to name the `far`, whole and alive. And one made before the list is read: the lock's file names the `far` | Before the sweep nothing is sent. The sweep: TERM to the entry marked as the sidecar, then KILL to it; only with the lock the other entries are checked and ended. After: `Dead`, the close carried out once, the row `closed`; a whole pass of recovery claims no start. Each control: "sidecar not identified", **no send to anything** (the `far` named by the file is not the marked entry and holds no descriptor of the lock's file), every entry `unverifiable` and still listed. In the last the list marks no entry as the sidecar |
| U2 | Machine service | A sidecar that cannot connect (one of before a restart of the machine service on another port, its KILL refused by the table); a close accepted; the same sweep | The machine service's sends: one TERM, to the sidecar. The sidecar's sends: its harness. The sidecar's `closed` row is the outcome, and the machine service's step 4 finds every entry gone **A process the harness starts after the list was read** is ended by the sidecar and is in the close's outcome, not in the receipt; with the sidecar unresponsive (U1) the same process gets nothing under the sweep and is ended by the close's own sweep |
| U3 | Machine service | **The path at the act, never as listed**: (d) an entry found by start 1's exact marker, listed while `launch.json` named 2, the sweep run after start 3 started; (e) one found by start 1's exact marker, listed while start 1 ran, the sweep run while start 2 is up; (f) the same, start 2 stopped | (d), (e), (f): the marker read again, no lock: it is ended, the receipt `ended` |
| U4 | Machine service | **The harness without its sidecar, and the machine service without a handle**: a harness that has become a program whose environment the system does not show, its sidecar killed, the machine service restarted with 6.5's sends refused by the table; a close accepted; **the entry taken from the real list**; the user's sweep of it. Once more on a table with no pid descriptor | The list has it as "the harness its sidecar left". The lock is free, so step 4 at once: it is ended, `Dead`, the row `closed`. With no descriptor: nothing is sent, the receipt names the pid to end by hand; the test ends it, and the next look is `Dead`. **The entry has no marker**: it is "found by `harness.json`", and it goes through the order as written and read back. **An order held at `possibly_issued` in a machine service that is killed there**, the machine service started again and the order asked again: nothing is sent under it, its outcome is the one written beside the mark ("interrupted"), the harness stays; the user's sweep of the list read again, under a new id, has the same end |
| H1 | Machine service | The script `chatty`, once its turn runs (it ignores its closed input and TERM); its sidecar killed; a process of the test's own beside it | The harness is the same process after its sidecar is gone; the table's sends show TERM and then KILL, to it alone, at 6.5's times; the other process lives; then `Dead` |
| H2 | Pure, and Machine service | `harness.json` naming: a live process of the test's with another start; the same numbers under another boot; no `boot`; a start other than `launch.json`'s; the machine service itself; and the boot's read failing | No send in any. `Dead`, `Dead`, `NotKnown`, `Dead` (2.6), `NotKnown`, `NotKnown` |
| H3 | Machine service | **A start that left no record of its harness**: the sidecar killed between the harness's start and the second write of `harness.json` (the test's hook), the harness alive and showing its marker; then the harness ended by the test | Past the grace the look stays `NotKnown` for as long as that process shows the marker, the page's line names it, and no start is claimed; after its end, `Dead` |

Already held and not repeated: a close of a running agent (14.1.1), which reads the
outcome's lists.

**Tests for 6.1.1**

> **Built.** The host has a test table for the snapshot and both moments
> (`tied::table`, by the launch's home; nothing of it in a product build),
> keeping real single reads and sends for a harness and its child that ignore
> TERM and live past EOF.
>
> **Built, without the separate fast control.** The macOS whole listing is fast
> and each separate read slowed, so reading every row would take over 5 s. This one
> run is against the machine's clock: it checks the deadlines and stands apart from the
> suite, run by its name (code.md section 6). The order and the outcomes below are held
> on the scripted table, each look's time given by the test, so no stall of the machine
> decides them.
>
> **Built, but for the marker.** A child is in its own session and its child at
> the tail, and the harness forks again after EOF while it still lives. **Not
> built**: a process tied only by its marker at the tail.
>
> **Built.** One TERM and one KILL for each proved identity, the entries already
> held signalled before that moment's listing, with the harness and its three
> descendants gone before 5 s and listed as `ended`. The new tree member is
> signalled before any process that nothing ties is read. A deadline that passes
> at the last KILL, before anything is seen gone, claims no end: each is
> `unverifiable`, the time having run out.
>
> **Built, by the manager's decision of 2026-12-13 on the two reviews of the close fix (6.1.1).** Every test of a result waits for the fact itself or cuts at
> a named call of the scripted table, never by the speed of the machine (the
> user: «正确性测试不是不该因机器快慢而过或不过，而是无论机器快慢都应该过»).
>
> **Built, by the manager's decision of 2026-12-14 on the re-check.** A cut is
> made by the named call waiting for the fact that its bound has passed (the
> product reads no clock of the test's, so a bound cannot be made to pass at a
> call without one), and it is judged wherever it fell: what was read is a
> prefix of the order, up to the named call at most; the count not read is the
> rest; nothing unread has an entry, an environment read or a send; one
> listing. No test asserts where in the prefix the cut fell. Each test goes red
> when the one line it guards is removed.
>
> **Built.** The bounds of a scan as absolute times of the end: the first look's
> 0.5 s, the TERM's and the KILL's scan bounds and what TERM's sends yield to, a
> late look and a joined end (`tests/host.rs`). Each moment lists exactly once,
> with a new process put in before each listing and signalled there; a moment
> past its scan bound lists nothing.
>
> **Built.** The listing, the step over the remaining rows and the marker search
> each cut at a named call, by the product's own snapshot: where the cut fell
> before the listing (the boot's read the slow one), nothing read after the
> boot, the held leader alone, the cut said; else what was read, the count not
> read, no environment asked after the cut, no entry for what was not read, one
> listing, and the held leader's lock free. A proof cut by a look's bound and a
> marker not asked for it are each held alone: a member of the harness's
> session whose link was cut, and a process whose link could not be read and
> whose marker was not asked, each without an entry and given TERM at the next
> moment; the tree's step counts each row under the harness it did not prove,
> as the trace shows it.
>
> **Built.** On a close's own times (TERM at 1 s): its TERMs stop before the next
> process once KILL is due, for the members held at the snapshot and for a
> batch that joins after it, and so do the reads between the moments, each held
> alone, the held leader having KILL next; a late look (the end's own, half a
> look before its deadline) gives TERM and KILL in turn, the leader first; a
> failed start's look whose work reached KILL's time does not sleep, and one
> whose snapshot took until its deadline gives TERM then KILL. The cutoff of the
> machine service's read is asserted as a value and as what the read waits by;
> a join's completion of the held leader's start is asserted as the join
> returns; the end waits for the harness's last line to be taken, not only for
> its output to be closed.
>
> **Built.** Each check of the whole table's proof held alone (the parent gone,
> the parent's start, the row's start, the child's start at its link), each case
> failing when that one check is removed.
>
> **Built.** A session member that changed session before the send, a parent
> that exits before its link is proved, and one that exits after.
>
> **Built.** A process shown under the machine service, read again under the
> harness, is still excluded by the listing.
>
> **Partly built.** A parent's or a child's pid that names another process after
> the listing, a child read again with another parent: no signal to the new
> owner. Changes between TERM and KILL, and a changed account, service or marker
> or a lost hold, are held by the earlier tests of rule A.
>
> **Built.** The leader's KILL refused: the warning, no final notice, the close
> still begun, the sidecar exiting at once; a failed start likewise, and a close
> after a failed start not known gone says no `closed`, and its last step does
> not wait for a connection that never drains. The real-process tests close only
> after the harness's own notice that it ignores TERM (a failed start's end
> begins after it), compare with the end's own deadline from its start and a
> small margin, and end every process they started also when they fail.
>
> **Built.** On the service's fixture, the sidecar's signals to its harness
> refused: the row `lost`, the harness ended by the machine service, then
> `closed` with the close's outcome and its `effect` once. Each send of the
> service is recorded when it is made and is the harness's; the first is checked
> against the row `lost` and the harness alive (in this fixture the harness ends
> at the TERM: one send); and the close has one sweep.
>
> **Not built.** With only a known child left, `closed` with that child listed
> and no 6.5 send.

**Decided by the user while this was written**: 144 (before every spawn of an agent, what
its earlier starts left is swept, a start after a recorded close included; what
cannot be ended does not stop the spawn and is told) and 145 (with the recorded
command's shell gone, what has its session is shown as "could not be confirmed as this
agent's" and ended by the user by hand; set aside by the user's decision of 2026-12-06, «b»). **OPEN, for the user: nothing.**

**Added by the third review**, the only additions, each because the finding has no
answer without it: the sidecar writes its own identity into its lock's file (which
process is the sidecar, after the machine service lost its handle); a launch's record is marked
`may_have_run` (that a start never ran is otherwise not evidence: only the mark's absence is); the harness a dead
sidecar left is an entry of the list by `harness.json` (an existing record, so that the
force-end can name it). Everything else in that review is answered by the two rules as
they stand, said more exactly.

| Third review | Rule | Place |
|---|---|---|
| A machine service of another data directory under the harness | A1, A2: it is the agent's by the tree; only this directory's machine service is named; its agents are dropped by their tag | 6.0; 6.1 step 3; T9 |
| Which entry is the sidecar after a machine service restart | A1: an identity written by its maker when true; no record is "not identified" | 2.3; 6.0; 6.3; 6.4 step 2; U1 |
| The fence for a first start and a skipped claim | B5: a number wherever it can be read, compared exactly; the mark apart from it | 6.0; 2.2; V4 |
| One put aside blocks what would free it | B6: it holds nothing; `NotStarted` from the ask | 6.0; 2.2; 2.6; V10 |
| A holder before its exec | B1: marked from creation; "held, by nothing identified" | 6.0; 2.2; 2.3; 2.6; N1 |
| A close by TERM reaches past the sweep's list | Not a rule: naming the sidecar asks for the close; each record owns its own sends | 6.4; U2 |
| An old attribution with a newer fence | B5: one fact | 6.3 |
| What is read again on the candidate itself | A1: listed once | 6.0; W3 |
| A lost record gives a complete empty sweep | A4: never ran only on evidence | 6.0; 6.4; V4 |
| A scan that failed: retry or spawn | A4: `failed` holds the spawn, `incomplete` does not | 6.0; section 9; W5 |
| The orphaned harness is in no list | A1: an entry by its maker's record | 6.3; U4 |
| The claim's clock and the timer | B8: the machine's origin; the timer is a prompt | 2.7; V8 |
| A placeholder ages into `Dead` | `Dead` only on evidence (2.6) | 2.6; H3 |
| A stale exact-marker entry: two answers | B2: by its marker's start when the sweep runs; one answer | 6.4's table; inputs.md; U3 (d) |
| N1, the lock's retry test, L4's count | Not a rule | N1; commits 4 and 7 |
| "Nothing unseen follows" said too much | B3: the lock excludes workriver's acts only | 6.0; W7 |

**Finding by finding, second review**: which rule was incomplete, and where it is
answered. "Not a rule" is said where the fault was in the plan or a test.

| Finding | Rule, and what it lacked | Answered in |
|---|---|---|
| A sidecar's close can take the machine service by its parent or its session | A2: evidence against a tie, and the machine service as a named identity. The second execution of the machine service is gone | 6.0; 2.1; 6.1 step 3; commits 2, 3, 5; P2, T9, W8 |
| The boot was a time, which moves with the calendar on macOS | A3: the boot named per system; a failed read is no value | 6.0; 2.4; commit 2; P1, P2, H2 |
| Between a sidecar's start and its taking the lock, a new machine service sees the agent free | B1: who holds the agent had a gap | 6.0; 2.2; 2.3; 2.6; commit 4; N1 |
| A force-end puts the machine service and the live sidecar on the same processes | B1, B2: the live sidecar is the hand; the machine service's part is one signal | 6.4's sequence; U1, U2 |
| The lock's waiter, holding it for a moment, read as a live start; a wait under a lock | B6: one place takes the lock; held is "later", never "no right" | 6.0; 2.6; commit 7; V10, V5 |
| The harness a dead sidecar recorded, and a held child, were under none of the four ties | A1: "we made it" is the first tie, not a fifth case | 6.0; 6.5; H1, H2 |
| A sweep order replayed after a later start had ended | B5: the fence is durable and travels with the entry | 6.0; 6.3; inputs.md 2.4; commit 6; U3 |
| The force-end is offered where the rule forbade it (the sidecar gone, the harness alive) | B2, B5: the right is the fence and the lock, not "it lives" | 6.4's sequence, step 1; 6.5; 2.6 case 2; U4 |
| The deadline could pass between its check and the spawn, and began again after a restart | B8: kept with the launch's record, read at the spawn under the lock | 6.0; 2.7; commit 7; V8 |
| A sweep cut short repeats its effects on another set | B4: one worker ever passes an action's `possibly_issued`; one cut short sends nothing again and is done with the outcome written beside its mark; who still wants the effect asks under a new id | 6.0; 6.4; commit 7; W7, W5 |
| The control for "readable, no such variable" was an empty environment, which is "cannot be read" | Not a rule: the test contradicted A4 | P1 |
| 14.1 still gave a bound in time; the sweep before a spawn had no foreign-marker control | Not a rule | 14.1's row; V1 |
| A sidecar that said `stopped` still holds the lock: the sweep found "a live start" and was done | B6 | 6.0; V10 |
| T2, T6, W7 and V3 could pass without the behaviour | Not a rule | `other`'s unmarked child; T6; W8; V3's two assertions |
| The event layouts lacked `boot`; the unit of a start on Linux | Not a rule: 4.3's table was not carried | 4.3; P3 |

Of the first review's findings the second left five not closed: the empty environment (P1), the sweep before a spawn
without foreign controls (V1), the deadline's effect (V8), the entry's attribution (U3,
inputs.md 2.4), and the machine service as a target (T9).

**A listed marker** is `name=value`, split at the first `=` (a value may hold one); it is
empty for a process tied without a marker.

**Limits stated, not asked**: macOS has no hold on a process that is not one's child
(6.0, A3); a kernel without pid descriptors ends nothing but held children, and the
user ends the rest by hand (6.4);
a machine service in its first moments, before its identity is in `<data>/lock`, is not yet
named (2.1); a harness whose own environment is not shown, when its sidecar died
between starting it and recording it (2.6); after a sleep a launch can be failed late,
never started late (2.7).

**Not verified here** (no code was run for this plan but two probes): that a `flock`
passes to a child and outlives its taker was run on macOS only (Darwin 25.6.0: held
after the taker's death while the child lived, free after the child's); for Linux it is
the manual's statement (flock(2): the lock is on the open file description, duplicates
by `fork` refer to the same lock, and it is preserved across `execve`), and N1 asserts
it on both. The third review's own probe (macOS) showed the three cases of 2.2: the
intended child keeps the lock, another child loses it at its exec, one held before its
exec keeps it until released. `kern.bootsessionuuid` was read unprivileged on this machine; that it stays
when the clock is set is XNU's source, not a test here (P2 holds the product's use of
it, not the kernel's behaviour). The boot's continuous clock for the deadline (2.7) is
by the manuals.

**Not in N2.3.** `inputs` and the page (above). `leave`
(N2.4). The restart message (N2.6). What the data service's process does when the consumer's
thread ends (12.2). The present system's `runtime/acp/host/close.rs` (the cutover removes
it).

**Size**, estimated: about 3,000 lines of source and 4,100 of tests; commits 5 and 7 are
the large ones.

### 14.1.3 N2.4 in full

**This section is the plan to implement.** No code was run for it but what was made
from the schema (below). Where sections 3 to 10 and this plan seem to differ, the sections are
the rule and the difference is reported, not resolved by a guess; the places where this
plan knowingly corrects a sentence of them are listed under "Corrected by this slice".
Everything marked *proposed* is this plan's own and nobody's decision. The plan was
reviewed four times: after the first review it was rewritten whole from its base rules,
and after the second, the third and the fourth it was changed only where a rule had not
been applied to its end.
Nothing below is an exception added for a finding.
"The mark" in this plan is the entry made begun, durable before the write (4.2); an
answer's and a stop's result is its entry's ([delivery.md](delivery.md) section 4).

**Whose part is whose.** The slice's branch built the adapter and was merged with the core
of the new delivery piece ([services.md](services.md) 11.3, part (h)). Before that merge it
was built and tested against the core of its time, changed in the commit that changed the
seam by the least that compiled; nothing of that was released.

| | Is | Built |
|---|---|---|
| **The adapter's** | Commits 5 to 7: the Codex adapter behind the seam of section 10. Of delivery it gives facts and writes what it is asked: `Echo`, `ModelOutput`, `Refused`, `TurnEnded`, `Unusable {reason, text}` before the end of the turn that failed so, `Usable`, and `ask(reason)`. It keeps no entry, no note and no timer, and decides no result | On the adapter's branch. Cases: T (but T11 and the core's half of T12), A, R, Q, D |
| **The core's** | The entries and their results (4.1, 4.2), "free" and the order (4.4), a message's `effect` at `ModelOutput` and `no_output` at a turn's end without one, the note that the harness cannot be used and the look once a minute (8.2), the frames `give`, `entry`, `unusable`, `usable` (3.3, 3.4), the session's guide taken at a message's `effect` | With part (h). Cases: N1 to N9, and what K, H and G say of an entry |
| **Both, at the merge** | The whole sidecar on the real binary; the Codex adapter with part (h)'s core | Cases X1 to X6; T11; of T12 what goes through the core (`no_output`, `effect` at the item's start) |

Commits 1 to 4 were made on the present core. The removal is not made on it: its *Goes*
list is that core's deletion in part (h), its *Added* list is in part (h)'s core, and its
tests are written once, for entries. Where a row below says
what they built of delivery (the present code's outcome and its words), part (h)
replaces it; what they built of requests (rule E) stays.

**Where the slice stands** (this revision, the one made after the measuring). Commits 1
to 3 are merged, and commit 4 is merged as the use cases (`tests/codex_real.rs`): 27
cases, 143 points for codex-cli 0.174.0. This section was revised once from what those
cases showed and from the user's decisions 167 (a harness's behaviour is tested by use
cases run against the real binary; nothing is recorded) and 168 (no CI until after the
cutover). **Where a delivery note of the measuring and a case differ, the case holds**:
the notes were written before the verdicts were made to come only from what the binary
did. What differed: a secret question ("not triggered" in the note; *not found*: the
request comes, unmarked); an answer after the turn completed and a registered tool's
`resolved` ("not triggered", "not sent"; *unknown*: not seen within the window); the
options a command approval offers ("not triggered"; *found*, exactly three); `processId`
(one point; ten, one a run); the count of points (113, then 110; 143). Rule M is
rewritten, and the parts "What follows from M", "The command's process", "A model's
question" and "Whether the question feature is on" are written anew.

**Revised again by the user's decision of 2026-12-06 on answers** (2026-12-06): **workriver does not verify
what the harness did with an answer.** The revision after the measuring had a rule P
(an answer's record claims what was observed of its item or its turn), the words
`Proved` and `Unproved`, a version gate (decision 161) and cases for each. All of it
is removed: rule E is the small rule it now is, "The version" says that nothing reads
it, and what commits 1 to 3 built of the proof is taken out by one change, "The
removal" (under "The commits"), before commit 6.

**Merged before it**: N2.2 (14.1.1) and N2.3's first part (the sidecar's side of close
and sweep). Of this slice's
matter, already there: the whole path of an answer in the core (`What::Answer`, the mark
before the write, `Adapter::answer`, the adapter's words about a request, `settle_all` at a
death or a close); `form` and an unknown `kind` carried whole; `raw` and
`frame` rows; a `tool` row's `pid` with the walk that lets `start`, `sid` and `leader` be
written; the quota's facts in the core (they become `Unusable` and `Usable` with the seam of section 10); the fake harness and its two rigs (the core
driven a step at a time, and real processes). **Not there**: any adapter but the fake,
and any table that picks one; a request that holds nothing, a limit, `expires`; `guide`
in any row, `usage` and `diff` in a `turn` row's writer beyond the last usage; `leave`;
a kept frame of the real binary (the Codex probe kept a selection of 198 frames in a
spike branch, some of them with fields projected away; of N2.0 only the conclusions
written into this file were kept: no report and no frame); a model stream scripted in
Rust (the probes' were Python); on the data service's side, anything that records a request or
makes an answer (`inputs`: N4's slice A2).

**What this slice changes in `crates/workriver`**, all of it, each in the commit that
makes it necessary so that every commit builds the whole workspace:

- Commit 1: every place that writes one of the fake harness's lines about a request
  by hand (`tests/sidecar_delivery.rs` and `tests/consumer.rs`, each with single cases
  and a random driver).
- Commit 3: every literal of the sidecar's `Launch`, which gets the new field (a struct
  literal names every field, optional or not).
- The removal: the second marker leaves every asker of it, and the fake's
  lines `proved` and `unproved` leave the two test files ("The removal").
- Commit 7: nothing. No line of `crates/workriver` makes a sidecar before the cutover: the
  sidecar's loop with the table's adapter is run by the tests' role alone (`FAKE_TABLE`).

No row is added or changed, and no frame's handling.

#### The base rules

Three, and the cases are derived from them. Each is forced by a decision or by a fact.
(A fourth, rule P, said what an answer's record may claim of what the harness did
with it. It went with the decision of 2026-12-06 on answers: the record claims nothing of that.)

| # | Rule | Forced by |
|---|---|---|
| **C** | **The adapter says what is so of the harness; the core decides what follows for the record. Neither does the other's part, and what one needs of the other crosses by one named entry of the adapter's interface.** The core reads no `kind`, no option and no frame, and concludes nothing about a harness from what it saw; the adapter keeps no record and decides no outcome. Nothing reaches the adapter by a side way (the process's environment, a file) and nothing it must know is left on the other side | Section 5's first paragraph and section 10 (N3 adds an adapter and nothing else). The fact that what ends a request is the harness's own frame (Codex's `serverRequest/resolved`, or the reply to a call of ours), so a rule in the core that read frames, items or turns would be wrong for the next harness: N2.1's was. The fact that what 5.1 needs was on the wrong side with no way across (the agent's token and the final PATH: in the host) |
| **E** | **workriver records what it did and what the harness said, and concludes nothing from what the harness did afterwards.** For an answer that is: not written, and why; marked; its exchange with the harness complete, or refused. A request is open until its answer's exchange is complete, the harness says it is over, or its start is gone, whichever comes first; it is settled once, and an answer marked for it gets its one outcome in that step. **No part of this needs what one harness alone gives**: every word is one a JSON-RPC exchange has, or one an adapter may never say. The end of a turn or of an item names no request; time names none, but for the one limit where no event can ever come | The user's the decision of 2026-12-06 on answers («为什么要去证实不证实？ 结束 把状态传过 画面上的agent页面能看到 teamlead也能看到交付物 不是吗？»): what the harness did with an answer is seen in the agent's output and in what the agent delivers. Measured: `serverRequest/resolved` came before the turn's end in races where the answer was not taken (4 of 8 on 0.172.0; M18), so that frame says the request is over and nothing of the answer; and it came after the turn's end in every unanswered control, so a turn's end says nothing of a request (5.5). The user's requirement of 2026-12-06 («现在workriver用到的接口 都必须acp能实现»): what workriver uses of a harness must be something ACP can provide, so an answer cannot wait for a frame ACP does not have. Decisions 87 (events first) and 100 (the one limit) |
| **M** | **Nothing is built on a behaviour of Codex until a use case run against the real binary has shown it.** The case says what Codex is given and what is expected; its verdict, for each version it was run on, is one line of that version's list. **The case is the evidence, and nothing of a run is kept.** One case shows what it triggered and saw, and nothing more: what it did not trigger is "not triggered"; what it did not see before its window ended is "unknown"; a point no counter-frames can be written for is baseline only. None of the three is built on, and none is read as "does not happen". What is not shown takes the cautious branch that already exists (a refusal, a notice, no mapping) and gets no branch of its own | The user's decision 167. The user's rule for this design (an assumption the plan rests on becomes a first step that tests it; what is measured is kept apart from what is assumed). The fact that a kept frame of an old version shows only that the code still reads that old version |

##### What follows from C

- **One predicate, "a request the harness waits on"**, replaces "a request is open" in
  the three places that read it for what is under way: `under_way`, the state `blocked`,
  and whether a span begins or stays open (4.5). Everything else about a request
  (`pending_added`, one answer, its settling, `gone` with its start)
  reads that it is open and nothing more. The adapter says which it is with the fact
  (`holds`); no branch names a kind.
- **The adapter gives a model's question as a request the harness waits on**
  (`holds: true`), like an approval. **A cautious choice, not a finding**: no case
  showed an unanswered question letting its turn go on, and none showed that it cannot
  (Q2: unknown within one window; 5.5). The frame's `isBlocking` was `false` in every
  question frame and is not read. If a harness does go on with such a request open,
  the history under rule E is what the rules give; the other value, `false`, is the
  one the `denied` card already uses.
- **The limit is the adapter's number and the core's timer.** The adapter gives
  `expires` with the fact; the core writes the time into the `request` row and returns
  one timer; the timer is one more input of the request's table below.
- **The guide: the core knows which guide a session holds, the adapter knows how to give
  one** (*proposed* split; 5.1's table is the behaviour). Which guide the session holds
  is a matter of record (the `launch` row of the start that made the thread, the `prompt`
  row of a message that took effect), so the core keeps it and asks the adapter to put this
  binary's guide before a prompt while they differ; how a guide reaches the model at a
  start and before a prompt is the harness's own way.
- **`usage` and `diff` come with the fact of a turn's end.** The core stores what it is
  given.
- **Which adapter runs is one table, harness name to adapter**, in the sidecar crate.
  The fake is not in it: the tests add it.

**The entries, whole.** Everything that crosses between the adapter and the rest, and
the one way each crosses. The one in bold is new here; without it 5.1's environment
cannot be built as that section says.

| What crosses | From, to | The one entry |
|---|---|---|
| A prompt (with the guide, when the core asks for it), a stop, an answer | Core to adapter | `prompt`, `stop`, `answer` |
| What a line of the harness says | Adapter to core | The facts of `read` |
| The harness's program and arguments | Adapter to host | `command` |
| **The environment the harness is started with**: `WORKRIVER_TOKEN`, `WORKRIVER_AGENT`, `WORKRIVER_HOME`, `WORKRIVER_PORT` and the final `PATH` | Host to adapter | **The adapter is made with it.** The host builds these five once (one function beside the harness's start, from the agent's token it took out of its own environment and from `launch.json`; the final `PATH` is the one it already computes, its own directory before the launch's) and uses that one value twice: to start the harness's process, and as the second argument of the function that makes the adapter. So what 5.1 sets in `shell_environment_policy.set`, at a start and at a resume, is by construction what the harness's own process has. **Neither the host nor the core writes the value anywhere of its own**: not into `launch.json`, not into a row either of them makes, not into a log; its `Debug` prints the names only. That is a statement about what workriver writes, not about what the harness sends back: a frame the harness returns is kept as received (decision 98) whatever is in it, which is M4's matter (it found that neither reply gives the environment back) |
| That the harness cannot be used now, and the question whether it can be used again | Adapter to core; core to adapter | The fact `Unusable {reason, text, of}` (`quota`, `sign_in`), given at the error and before the `TurnEnded` of the turn that failed so; `of` is one of two: the turn that failed so, or the write answered so, with its entry; the turn's end carries no reason. `ask(reason)`: the adapter writes the harness's own read for that reason and returns true, and gives `Usable` when the read says so; false when it has none, and the core tries with the message (8.2, section 10). Codex: `account/rateLimits/read`, for `quota`. The adapter keeps no timer and no schedule: the minute is the core's |
| How the harness is asked to exit | Core to adapter | `leave` (below) |

##### What follows from E

**Two words of the adapter, each about one request, each said at the frame that
carries it; and one thing the adapter says with an answer's write:**

| The adapter says | It means | For Codex | For an ACP agent (by its schema; none was run) |
|---|---|---|---|
| `Resolved {instance}` | The harness says this request is over | Its `serverRequest/resolved`; for a request that is answered by a call of ours (the `denied` card), that call's reply `{}` | No frame says it. The adapter says it when it has itself ended a request it did not answer: the `cancelled` reply ACP asks of the client for every pending permission request at a cancel |
| `AnswerRefused {instance}` | The harness refused the answer's write outright | An error reply to a call of ours that is an answer (the `denied` card). A reply to a request of Codex's is a JSON-RPC result, which has no reply: the adapter says this word of nothing else | Never said: an answer is a reply |
| With the write of `Adapter::answer`: whether a reply to it is to come | The answer's shape: a reply to a request of the harness (none is to come), or a call of ours (one is) | The three approvals and a question: a reply. The `denied` card: a call | A reply, always: the response to `session/request_permission` with the selected option |

**The pipe's writer tells the core when a write is done.** The core does no I/O: it
gives the write as an effect that names its action, after the mark is committed. The
loop only queues those bytes (`host/input.rs`: a thread writes what the loop queues,
so the loop never waits for the harness to read). **The word comes from that
thread**: when it has written a queued write whole, and the write names an action, it
puts one input into the loop's queue, `Written {action}`, the way a failed write is
reported from there already (its `failed` callback, which becomes `InputBroken`).
Queued is not written: a write still in the queue when the harness goes, when the
pipe fails or when a close fences it gives no `Written`, ever. So a death after the
queueing and before the bytes are out leaves the entry begun and without a result:
`unknown`, said by the sidecar when the harness is gone, and by the agent's next start
from the file when the sidecar is (4.2). The thread already tells a waiting caller whether a write was written
whole (`write_acked`, which the tests' fail point uses); `Written` is that word, sent
to the loop without anyone waiting. **The thread sends it for every write that names
an action** (it knows no kinds); **the core acts on it for an answer (below) and for a stop**,
whose outcome `effect`, it then gives if the span's end has not given it
already (4.5); it drops it for a prompt, which no write settles.

Nothing else is a word about a request or its answer: not an item's start or end, not
a turn's end, not the order of two frames. **What the harness did with an answer is
its output, and workriver draws no conclusion from it** (the decision of 2026-12-06 on answers).

**Checked against ACP** (the user's requirement: what workriver uses of a harness
must be something ACP can provide). A request with its options and what it is about:
`session/request_permission` carries them. `holds`: the agent waits for the response.
An answer: the response. The request over with no answer: the adapter's own
`cancelled` reply, or the agent's end. `AnswerRefused`, a time limit (`expires`) and
a request that holds nothing are said by an adapter that has them and by no other;
the `denied` card is Codex's, and no rule needs it. The adapter's own number of a
request, and "an answer is written only when its reply can name one call", are
JSON-RPC's. A prompt's evidence is the same on every harness
([delivery.md](delivery.md) section 5).

**What each word names.** A request's identity in the record is the `seq` of its
`request` row (5.5). The harness's own id is not one: it is used again across launches,
and nothing says it is not used again within one. **Across the adapter's boundary a
request has one name, the adapter's own number of it** (`Asked.instance`: 1,
2, … in the order the adapter reported them, for its own life, which is one
start's). The core keeps that number with the open request and finds its row by
it; the `seq` does not cross to the adapter, and
the harness's id does not cross to the core as a name: both words carry the number,
and so does the answer the core hands the adapter (`Adapter::answer`: `HarnessRequest`
names the request by `instance`; its `id`, the harness's own, stays as merged, and is
what a reply is addressed with, never what a record is found by). A request takes one
answer in flight (4.4), so the number names one answer too. One name, given once by
the side that reads the harness, so nothing has to bind two.

**An answer is written only when its reply can name one call.** A reply to a request
of the harness is addressed by the harness's id and by nothing else (the `denied`
card's answer is a call of ours, with an id of ours). A request awaits a reply
while the adapter has written none to it and has not said `Resolved` of it. When the
request an answer is for is the only one of its harness's id that awaits a reply, the
answer is written, in whatever order the answers of several requests come. When another
request of the same id awaits one too (a harness that used an id again while the earlier
call was unanswered), a reply of that id cannot say which call it answers: **nothing is
written, and that is known before the mark, so the answer is never marked.** The adapter
is asked for an answer's write before the core marks the answer, in the order a stop
has (`core/mod.rs`, `stop`): the adapter fills `Out`, of which nothing has
reached the harness; with a write in it the core notes the request answered, marks the
entry begun, commits, and only then gives the write to the harness; with none
there is no mark. An adapter writes for every answer it
can address (the `denied` card's too), so no write means no attempt. The adapter logs
why, and the entry ends `not_done`, `cannot_read`, never begun: the answer does not fit its
request as the harness holds it.
No word is added, on the wire or to the adapter's two, and neither of the two is said.
Neither request is moved: both stay open with no answer written, each holds or not by its own
`holds`, and both cards stay open. A second answer the core reads for either while both
still await a reply gets the same outcome.

**Which request a `serverRequest/resolved` names is a question about the harness, so
the adapter answers it, and nobody else does** (rule C): the frame has the harness's
id and nothing else. What the adapter keeps for it is **one set: for each harness's
id, the requests it reported whose `serverRequest/resolved` it has not yet read**
("owed" one; a request the adapter made of a notification, the `denied` card, has no
such frame coming and is not in it). A request leaves the set at the frame read for it
and at nothing else.

**A `serverRequest/resolved` names a request when exactly one of its id is owed.** Then
the adapter says `Resolved` for that one, and it is owed no more. With none owed, or
with more than one (a harness that used an id again before it resolved the earlier
request), the frame names nothing: it is logged, the adapter says nothing, and nothing
is moved on either side. The requests of that id stay owed, so a later frame of that id
names nothing either, and each stays as it is until the harness's end. Evidence that
cannot be given to one request is given to none. The set
is one small type beside the trait, which the fake and the Codex adapter
both use, so the rule is written once.

The core does not choose: it finds the open request that has the number a word
carries, and a number no open request has is the table's "nothing".

**The core's table**, whole. A request is open with no answer marked; open with an
answer begun that has no result; or settled. It is
settled once, its `settled` row says how, and **an answer marked for it gets its one
outcome in the step that settles it**:

| The core is told | Open, no answer marked | Open, an answer marked | Settled |
|---|---|---|---|
| `Written`: the answer's write is done | — | No reply is to come: the answer `effect`; the request `settled` `answered`. One is to come: nothing | Nothing |
| `Resolved` | `settled` `withdrawn` | The answer: `effect`. The request: `settled` `answered` | Logged, nothing |
| `AnswerRefused` | Logged, nothing | The answer: `not_done`, `refused`. The request: `settled` `withdrawn` | Logged, nothing |
| Its limit (a request that has one) | `settled` `withdrawn` | Nothing: the word that ends it is still to come | Nothing |
| The harness's death; a close | `settled` `gone` | The answer: `unknown`. The request: `settled` `gone` | Nothing |

`effect` says: the answer's exchange with the harness is complete, or the
harness said that its request is over. `unknown` says: the answer was
marked, and the harness went before either. Neither says what the harness did with
the answer. A request
is not settled by its turn's end, and nothing moves a settled request or an answer
that has its result: a `serverRequest/resolved` that Codex sends after an approval
was answered finds the request settled, and is logged.

**Removed by the decision of 2026-12-06 on answers**, from what commits 1 to 3 built: the words `Proved` and
`Unproved`; the second table, of an answer `unknown` whose request was settled, with
the core's memory of such answers and the proof that came late; the
condition "resolved, an answer written, holds nothing, still open": a request is
settled when its answer's exchange is complete, so its agent is not `blocked` while what
was approved runs. The code is "The removal", under "The commits".

**What the Codex adapter says, and when.** It keeps, per request, its number, the
harness's id, whether its `serverRequest/resolved` was read (the set above) and
whether a reply was written to it. It keeps nothing of the item or the turn a request
names, and nothing of the option.

| The adapter reads | It says |
|---|---|
| `serverRequest/resolved`, naming a request (exactly one of its id is owed one) | `Resolved`, at once and whatever else is so of that request (the core settles by it a request nobody answered, and logs it for one already settled by its answer) |
| The reply to a call of ours that is an answer (the `denied` card), which ends that request | `{}`: `Resolved`. An error: `AnswerRefused` |
| The start or the end of an item; the end of a turn | The item's row; `TurnEnded`. No word of any request |

A request the harness has not
resolved is open, whatever its turn did, until its `resolved` or the
harness's end (measured: after an interrupt `resolved` came after the turn's end in
each of the unanswered controls that were run. That is what those runs showed, not a
promise that it always comes: when none comes the request is open until the harness's
end, as K3 has it).

**One history, step by step.** It is kept because the adapter's `holds: true` for a
question is a choice (rule C, above): it says what the table gives if a harness goes
on with a request outstanding. It is a Lines case (Q7): 0.174.0 did not give it (Q2:
unknown), and nothing showed that it cannot.

| # | Read, or done | The adapter says | The request | The answer, and its delivery |
|---|---|---|---|---|
| 1 | The question's frame, in a turn | `Request`, `holds: true` | Open: `pending`, the agent `blocked`, under "needs you" | — |
| 2 | Items of that turn start and complete; no `resolved` | Each item as any item is said | **Open, as before.** No frame named it. The agent stays `blocked` (4.5: a request the harness waits on is open) **and its output grows**: the page shows both, and the card is still answerable | — |
| 3 | That turn's `turn/completed` | `TurnEnded` | **Open.** The span stays open and `blocked` (4.5) | — |
| 3a | Only if Codex sends it: `serverRequest/resolved` of the question, then or later | `Resolved` | `settled` `withdrawn`: by its own frame, not by the end. The span ends: `idle`, `free` | An answer that arrives after it: `not_done`, `request_ended`, "not delivered: the request has ended" |
| 4 | Otherwise an answer is read, in that turn or after it; the mark; the result is written, and the write is done | — | `settled` `answered`. The span ends | `effect`, "answered" with what he chose |
| 5 | `serverRequest/resolved` of the question, if Codex sends it | `Resolved` | Settled: logged, nothing | Nothing |

**What this history costs, stated**: from step 2 to step 3a or 4 a live agent that is
working, or free, is shown as waiting for the user. If a use case ever finds that
Codex does go on with a question open (Y7, the case to add), the answer is the adapter's other value, `holds: false`, which the core already
carries (H1 to H6): the card then holds nothing, and no rule is added.
##### What follows from M

**The use cases are the evidence** (the user's decision 167: «测试应该记录usecase，输入什么给codex，
然后期待什么行为»). They are `tests/codex_real.rs` with its support in `tests/codex/`,
merged as commit 4. Each case says, in its own doc: what Codex is given, what is expected,
and what 0.174.0 does. It drives the real `codex app-server` in a temporary `HOME` and
`CODEX_HOME`, the model a scripted Responses stream on 127.0.0.1 (`tests/codex/stream.rs`):
no model, no network, no account, nothing of the user's own Codex directory read.

- **A case states points, and each point gets one of four verdicts, computed only from
  what the binary sent** (frames named by request, item and turn id): *found* (every part
  positively seen), *not found* (a part seen otherwise), *unknown* (a part not seen within
  the window), *not triggered* (what the point is about positively did not come). A run
  that could not collect what its points read fails the case; that is no verdict.
- **What a version does is one list** (`tests/codex/expected.rs`): for each point its
  verdict, and whether it is *checked* or *baseline only*. A checked point has
  counter-frames: `every_case_can_fail`, which needs no binary and runs in every `cargo
  test`, feeds each case's own judge frames in which the behaviour is otherwise and
  requires another verdict. A baseline point has none (the behaviour could not be
  provoked): **it detects a change and proves nothing, and nothing is built on it.**
  0.174.0's list has 143 points of 27 cases, 135 checked and 8 baseline only.
- **Nothing of a run is kept.** The frames stay in memory. A failed case writes its
  frames to a temporary directory, scrubbed of this machine's paths and names, for the
  one who reads the failure. No file of frames is in the repository, none is read by any
  test, and the file has no word "recorded" left for a harness's frames. (The frames of
  workriver's own protocol, `tests/__fixtures__` of `tests/frames.rs`, are another
  thing: test data of this project, no door (3.2), and not a record of a harness.)
- **The binary comes from the environment** (`CODEX_BIN`, else `codex` on `PATH`) and
  its version from the handshake. The cases are `#[ignore]`: `cargo test --workspace`
  lists them and runs none. Run: `CODEX_BIN=<path> cargo test -p workriver-sidecar
  --test codex_real -- --ignored`. That verifies: each case's points against its
  version's list, and **a version with no list fails**. `--collect` reports instead and
  prints the list as the version gave it, and ends as collected, never as passed.
- **No CI for these cases until after the cutover to main** (decision 168; a workflow that runs the whole suite of next exists since 2026-12-09 at
  the user's word («让opus现在实装一个跑全量的workflow 以后看cicd的结果», «opus本地照样跑测试，需不需要复查靠cicd»); it installs no harness, so it runs none of these cases). Until then the cases are run
  by hand on the Mac, and on a Linux host with Codex installed when Linux must be
  shown. After the cutover a workflow installs each Codex version and runs them all.

**What the adapter may rest on**, by M: a checked point that is *found*, or *not found*
(a positive sign that the behaviour is otherwise). A point that is *unknown*, *not
triggered* or baseline only carries nothing: the adapter then has what the frame itself
says and the cautious branch that already exists (a refusal, a notice, no mapping). No behaviour gets a branch of its own for not being shown.

**The four kinds of test.** Which kind a case of the product is, is said in its row
(under "Acceptance").

| Kind | Runs | Is | Is evidence of |
|---|---|---|---|
| **Core** | Everywhere, in `cargo test --workspace` | The real core and the fake adapter, a step at a time (`tests/core.rs`), or as processes (`tests/process.rs`). A timer is an input the test gives; no case of this kind sleeps | The core's rules |
| **Lines** | Everywhere, in `cargo test --workspace` | The Codex adapter and the real core, a step at a time, fed lines **written in the test's own code**, each in a shape a checked point has shown. For what the binary gives only by chance or cannot be made to give: an order of two frames, a reply that never comes, an id used twice | **The adapter's own rule, never Codex.** A Lines case says in its name or its doc which point its shapes are from, and proves nothing of the binary |
| **Real** | Where Codex is installed; `#[ignore]`, run by name | The product's code on the real binary with the scripted stream: the Codex adapter and the real core (commits 5 and 6), the whole sidecar (commit 7) | That the adapter does on that version what its row says |
| **Live** | By hand (decision 163) | The same with the user's login and one model turn. Four cases in all | The account, and a real model once |

**The reviewer of a Real case of an approval.** The use cases that make Codex ask its client
for an approval (M9, M13 to M15, M18) start the thread with `approvalsReviewer: "user"`. The
product starts every thread under `auto` (5.1), where Codex's automatic review decides and
no approval reaches the client (M20, M21). So the Real cases of the product under those
givens (A1, A2, A5, A8, A11) change the product's `thread/start` on its way to the binary,
in the test and nowhere else: the reviewer `user`, and the sandbox the use case had. The
product's write is kept as it was made; everything Codex sends, and all the product makes of
it, is the product's. A question (Q5, Q6) and an MCP form (R2) reach the client under `auto`
itself and run unchanged; R2's registered tool is added to the call the same way (the
product registers none).

A **Real** case is ignored and not skipped at run time: a test that passes because the
binary is missing would be a sign in the place of the condition. A commit that adds Real
cases is delivered with the output of their run and the version it ran against.
**Wherever the binary can be made to do the thing, the case is Real**; Lines is for the
rest, and is the smaller part.

*Turned down*: a scripted app-server program (the present system's
`tests/__fixtures__/hosted_app_server.rs`). Its frames are written by hand and simpler
than the real ones, and a test against it would say of Codex what only Codex can say.
*Dropped by decision 167*: the kind "Replay", its `recorded/` and `made/` files, the
variable `WORKRIVER_CODEX_RECORD`, and the sentence that a later test "reads the
recording of" a measuring case.

##### The version: nothing reads it

Decision 161 (the user's, 2026-12-05) held back what is concluded from a measured
behaviour for a start whose harness reported another version than the measured
one. **The user removed it on 2026-12-06** («去掉»), with the proof of an answer that it
mostly guarded (the decision of 2026-12-06 on answers). What stood behind it, and what each needs now:

| Was gated | Now | Does it need a version |
|---|---|---|
| `answers`: before the adapter said that an answer was proved | Gone with the proof. An answer's record is workriver's own act and Codex's own word (rule E) | Nothing is left |
| `marker`: the second marker of a session (decision 96) | Gone: leftovers are found by workriver's marker, or by the `harness.json` record (6.2, 6.3) | Nothing is left |
| `processId` as the command's process id (M6) | Never mapped | Nothing is left |

So **`measured`, `RESTS_ON`, `src/adapter/codex/VERSION` and the test that computed
it are removed, and `second_marker` goes whole** ("The
removal"). The version is what the handshake's `userAgent` gives: recorded in the
`launch` row and in `runs_version`, shown, and read by no rule.

**What tells of a changed Codex is a run of the use cases against it** (rule M): a
point whose verdict differs from the list fails the run and is a finding, and the
adapter is changed for it or the list corrected. Between an update of Codex and that
run nothing has compared the new version with anything (decision 168: by hand until
a CI runs these cases; the suite's workflow of 2026-12-09 does not), and the adapter does on it what it does on 0.174.0.

**How commits 5 to 7 are tested.** A Real case of the product runs on the installed
binary; a version with no list fails the whole run, by M.

##### The command's process

**M6, ten runs** (five commands that ran at once, five after an approval), each command
reporting its own pid and its shell's, the system's table read beside it: Codex's
`processId` was in every run a small number that named neither. After an approval it was
null at `item/started` and present at `item/completed`; the approval request carries
none. What the number is was not established (it was not looked for in Codex's source).
It is mapped to nothing and stays in `raw`.

Which processes a dead start left is not judged from the rows it wrote in the agent's file (the user's decision of 2026-12-06,
«b»). `harness.json` and `launch.json` are records of processes and are read as before. So what finds what a Codex command left is:

| The tie | Shown by | Finds | Does not find |
|---|---|---|---|
| workriver's marker in the tool's environment (5.1, 6.2) | M19: the five reach the tool, at a start and at a resume | A command and whatever it started that kept its environment | The tool's shell itself where the system withholds its environment (macOS, N2.0); a process that cleared its environment |
| The parent walk and the harness's session, while the harness lives (6.1) | N2.0, N2.3 | At an ordinary close: everything under the harness | Nothing after a crash: the harness is gone |

After a crash of the sidecar, a process that carries no marker readably is not listed
and not ended by workriver; it is ended by hand or by a restart of the machine (6.1's
sentence on the machine's process list).

#### A model's question: what the cases showed

**Observed by the user, 2026-12-04, in Codex's terminal, 0.173.0**: a question does not
stop the agent; the answer, given later, comes back quoting the question, and the agent
goes on with what was held. No case goes through the terminal and none ran 0.173.0, so
by which way that terminal showed that question is not known. What is known is what
0.174.0's app-server gives a client, and it has **two question tools**:

| | `request_user_input` | `request_user_input_async` |
|---|---|---|
| Offered to the model | Described to it as "only available in Plan mode"; its request reaches a client only with the feature `default_mode_request_user_input` on (off by default) | With the feature on or off |
| What a client gets | A request `item/tool/requestUserInput`, with an id, for the call's item: the questions, each with its fields (Q1) | **No request.** An `agentMessage` item with `delivery: "async"`, `phase: "final_answer"`, `questions` (each a title and options) and a text that lists them (Q0) |
| What the model gets | With the feature off: "request_user_input is unavailable in Default mode", and the turn completes (Q0). With it on: nothing until the request is answered | `{"accepted":true}` at once |
| The turn | **Waited, as far as was seen.** Unanswered: no further request to the model and no end of the turn within the window (Q2: unknown beyond it, so not a finding that it always waits). Answered: the further command ran, in three runs of three (Q3). Ended by an interrupt: it did not run | **Goes on.** The tool's own description: it "returns immediately without ending the turn", and a reply "arrives asynchronously as a new user message" |
| Looks like what the user saw | No | Yes, as far as a client's side can say. Not shown: that 0.173.0 has this tool, or that its terminal used it |

**What each point gave, where the file expected otherwise or did not know:**

| The point | Expected here | 0.174.0 | What follows |
|---|---|---|---|
| `isBlocking` (Q1, Q2, Q3) | `holds` was to be read from it, "unless Q2 contradicts it" | `false` in every question frame: in the three answered runs, where the further work ran, and in the unanswered one, where nothing more happened within the window | **The field is not read**: it was the same where the turn went on and where it did not, so it tells nothing apart. What `holds` should be was not measured: the adapter gives `true`, by choice (rule C). No blocking question could be made to compare (baseline only) |
| What shows an answer was taken (Q3) | A frame after the answer that names the request or its item, absent from the control | **None.** Only `resolved`, which the control has too. The answer was in the call's output to the model, which no client reads | Nothing claims it (the decision of 2026-12-06 on answers): the record of a question's answer says that it was written and that Codex then closed the request, as for any answer. M8 shows why nothing more could be said: `resolved` and a completed turn also followed an error reply |
| A question with no choices (Q1) | A text field alone | Refused by Codex before it is asked: "requires non-empty options" (not triggered, baseline only) | Every question that arrives has choices. The form keeps `options?` optional: it is workriver's and N3's too |
| A secret question (Q1) | `isSecret: true`, and the adapter refuses it | **`isSecret: false`**: the model's `is_secret` is not carried | The refusal stays (a frame that says secret is refused) and never fires on 0.174.0. A question the model meant as secret is shown and its answer stored: OPEN 23 |
| An answer after the turn completed (Q4) | Unknown; history 2 was written for it | No turn completed with its question open within the window: unknown | Nothing is built for it. If it ever happens, rule E's tables say what follows (below) |
| An error reply to a question (M8) | Not known | The model is given `{"answers":{}}`, the request is resolved once, the turn completes | That is what a refused (secret) question does to its turn |

**So a question goes the way of an approval, and nothing of it is a case of its own**:
it arrives, the agent is `blocked` and it is under "needs you"; an answer is written
as the result; and `Resolved` at its `serverRequest/resolved` gives the answer its
outcome and settles the request (rule E). The
earlier OPEN 15 (a question that does not stop its agent and that nobody answers) is
no longer asked of the user: what the rules give for it is the history of rule E,
its cost is stated there, and Y7 is the case that would replace the choice by a
finding. **A question whose turn ended with it open** was not seen (Q2, Q4: unknown).

**The asynchronous question is not a request** (5.5). The agent keeps working.
N2.4 records the message; the data service makes its card, answered by a
message (page.md 8.4).

#### Whether the question feature is on, read when workriver starts on a machine

The user's decisions: 165 («workriver能检测到设置？ 启动的时候可以检测一下加个提醒»), and on
2026-12-06 «我的意思是workriver启动的时候查一下本机的设置 然后通知user»; «workriver可以只读。
禁止sidecar发送给harness». Decision 164 stands: workriver sets nothing of that feature.

- **Who reads, and when.** The machine's service: at its start (the user's words above)
  and when the user adds the harness ("add harness", [runtime.md](runtime.md) section 9,
  the user's design of 2026-12-13, L1). L1 checks the program and its version.
  Reading the question setting at either point and recording it on
  `machine_harness` ([data.md](data.md)) are not built yet.
  No agent's start reads anything, and no sidecar or adapter takes part.
- **What is read.** Codex's configuration file of the user the service runs as (the one
  under `CODEX_HOME` when the service's environment sets it, else Codex's default place),
  opened read-only, for one setting: the feature `default_mode_request_user_input`. Nothing
  else of the file is kept, logged or sent anywhere.
- **What leaves the read.** One value on the machine's Codex row, `questions`: `on`,
  `off`, or empty for "cannot tell" (no file, a file that cannot be read or parsed).
  **A parse error's text is never logged**: it can quote the file. The log says only
  that the file could not be parsed.
  The setting absent from a file that was read is `off`: that is Codex's default
  (0.174.0: a question's request came only where the feature was set). **Only that
  value leaves the machine**, with the row.
- **Nothing read from that file is ever sent by a sidecar to a harness.** The value is
  no part of a launch, of a prompt or of any call.
- **The user is told when it is `off`**: the page shows it with the machine's Codex,
  and where a Codex agent is started there. Empty shows nothing. The sentence and its
  place are the page's.

**Stated limits.** The value is the user's file as it was at the service's start: a
change is seen at the next start or the next "add harness". A project's own Codex
configuration, or a managed requirement, can give a thread another value than the
user's file (seen on 0.174.0 for a project's file); the reminder says what the user's
file says and claims nothing of one agent.

#### The commits

Each leaves `cargo test --workspace` green on macOS, the whole workspace: a commit that
changes a name or a type another crate uses changes that use too. Names of files, types
and functions are **[two-way]**. A commit corrects the sentences of this file that it
makes untrue. Lines are estimates: source, then tests.

| # | Where (`crates/workriver-sidecar` unless said) | Adds | Deletes | Cases | Lines |
|---|---|---|---|---|---|
| 1 | `src/adapter.rs`, `src/core/facts.rs`, `src/core/mod.rs`, `src/testing.rs`; `tests/core.rs`, `tests/invariants.rs`; `crates/workriver/tests/sidecar_delivery.rs` and `crates/workriver/tests/consumer.rs` | **Merged. The core settles by the adapter's word alone**, with no inference of its own. (As merged it has four words and two tables; the removal leaves the two words and the one table of rule E.) `Asked.instance`, the adapter's number of a request: kept by the core with the request, given back to the adapter with the answer (a field of `HarnessRequest`, which gets no `seq`), and carried by every word, each found by it. The set of the requests owed a `resolved`, per harness's id, as one type beside the trait, used by the fake; the same type says whether a reply of an id can name one call, and the fake writes no answer line when it cannot. **The core asks the adapter for an answer's write before the mark** (the order `stop` has): no write is `not_done`, `cannot_read`, with no mark and the request not noted answered. `Fact::Withdrawn` renamed `Fact::AnswerRefused`, the fake's line with it. **In the fake, the harness's id (`req`) and the adapter's number (`instance`) are two fields and neither stands for the other; no line has a `seq`**: the fake adapter numbers the `request` lines it reads; its answer line carries both; the parser reads `instance`, and never `req`, from the refusal, and `req`, and never `instance`, from `resolved`, which goes through the set. At least one case of each crate uses a request whose `req` and `instance` differ in value, so that a line read by the wrong one fails | `Fact::ItemStarted` and its arm (**not `ModelOutput`**); `Open.resolved`; the core's two inferences from a turn's end; the fake's line `item` | K1 to K6, as they then were | 100 − 90; 350 |
| 2 | `src/adapter.rs`, `src/core/` (`mod.rs`, `facts.rs`), `src/host/mod.rs` (the timer), `src/testing.rs`; `tests/core.rs`, `tests/invariants.rs`, `tests/process.rs` | **A request that holds nothing, and a limit.** `Asked.holds` and `Asked.expires` (a duration); the three places of rule C's predicate read it from commit 1. `Timer::Request(seq)`; the `request` row's `expires` (the row's `at` plus the limit: `at` is a text the loop gives the core with each input, so the core adds a duration to a time it was given and still reads no clock); the limit's row of the table. The fake's `request` line takes `holds` and `expires_ms`; the model of the invariants test makes such requests, and its invariants `busy` and `span` read the predicate | Nothing | H1 to H7 | 160; 450 |
| 3 | `src/adapter.rs` becomes `src/adapter/mod.rs`; `src/launch.rs`, `src/core/`, `src/file.rs` (one read), `src/host/` (`mod.rs`, `harness.rs`, `input.rs`), `src/testing.rs`; `tests/core.rs`, `tests/process.rs`; **`crates/workriver`: every literal of the sidecar's `Launch`** (`src/agents/sidecars/files.rs`, and any merged by then) | **What crosses, beyond requests** (the entries of rule C). `Fact::Up.guide` (the hash of the guide a new session was given, none for a resumed one); `Adapter::prompt` takes the guide to put first, when the core asks for it; the core keeps the session's guide (from `Up`, else, for the session its launch resumes, from the one read of the file at its start beside the entries (4.2): the last `launch` row, or `prompt` row of a message that took effect, of that session that has one, read newest first over the three kinds' index and no further back than that answer) and writes `guide` in the `launch` and `prompt` rows; a message that carried it and took effect makes it the session's (as merged: at its echo; at its `effect` with part (h)). `Launch.guide` (`{hash, text}`, optional: absent, nothing is given and no row has one). `Fact::TurnEnded.diff`; `usage` and `diff` written in the `turn` row: the span's last harness turn's, when that turn reported its end, and none when it did not (rule C: never an earlier one's). **The environment**: built once by the host, used for the harness's start and given to the function that makes the adapter (`Make` takes the launch and it). **`Adapter::leave`**, called by the core when it reads a close, its bytes given with the effect that ends the harness (**the seam with N2.3**) and written as "`leave`, bounded" says below. `adapter::make(harness, …)` and `adapter::second_marker`, the table, empty. (As merged, `second_marker` also took the version at every asker; the removal takes it out.) The product's function still names nothing (commit 7 gives it the table); the tests' function names a marker, which is what S2 and S3 are driven with | Nothing | G1 to G4, L1 to L3, C1, S2, S3 | 300; 450 |
| 4 | `tests/codex/` (support), `tests/codex_real.rs`, `src/adapter/codex/VERSION`; `Cargo.toml` (dev) | **Merged. The use cases; no adapter.** The scripted Responses stream (`tests/codex/stream.rs`: a local HTTP server of the tests that plays a case's script and keeps, in memory, every request it was sent: its receiving end is what a case reads to know what the model was given); a JSON-RPC client of the tests over the real binary's pipes; a role of the tests' binary that is a stdio MCP server; the temporary `HOME` and `CODEX_HOME`; points, verdicts and the one window (`point.rs`); the list by version (`expected.rs`); the guard that every checked point can fail. **Cases M1 to M21 and Q0 to Q4** (as merged, also the ten runs of the feature list, which "The removal" takes out). Nothing is written to the repository by a run | Nothing | M1 to M21, Q0 to Q4 | 0; 4,960 as merged |
| R | "The removal", below: the sidecar crate's `adapter/mod.rs`, `core/`, `protocol.rs`, `testing.rs`, `adapter/codex/VERSION` and tests; `crates/workriver`: the askers of a second marker, and the tests that write the fake's lines | **The removal (the decision of 2026-12-06 on answers, and the second marker), before commit 6.** Rule E's one table as `Core::resolved` and one function for a refusal: an answer is `effect`, and its request settled `answered`, in one step, at `Written` when no reply is to come, or at `Resolved`; `Input::Written` and the adapter's word of the answer's shape are added | `Fact::Proved`, `Fact::Unproved`, the core's `Word` and `word`, the set of answers `unknown` and the late proof, `Doubt::NoEcho`, the state "resolved, an answer written, holds nothing", the version at every asker of a second marker, `VERSION` | K1 to K6, H3, H7, H8, S1 to S3, as they read now | 30 − 150; 150 − 350 |
| 5 | `src/adapter/codex/` (`mod.rs`, `wire.rs`, `session.rs`, `turns.rs`, `items.rs`, `quota.rs`); `tests/codex.rs` (Lines); `tests/codex_real.rs` and `tests/codex/` (the Real cases of the adapter, and their rig) | **The adapter without requests**: 5.1 to 5.4, 5.8 and 8.2's facts. `wire`: our calls' ids and their replies, the encoding. `session`: the handshake, `thread/resume` and its fall back to `thread/start`, **an error reply to `thread/start` as the launch's failure with Codex's own message as its reason** (5.1), the mode's three parameters, **the tool shell's environment from the value the adapter was made with**, no marker to MCP servers (6.2), and the guide. Nothing reads the version ("The version"). `turns`: `turn/start` with the delivery's id, the echo and the model's first output given as the facts they are, the harness turn named once per id by whichever frame is first, `ModelOutput`, the interrupt and its two replies, the end with the last usage and diff, and the revert of a turn that failed "cannot be used now" with no output (section 10). `items`: items to `message` (an asynchronous question among them, as the message it is), `reasoning`, `tool` (**no `pid`**: "The command's process"), deltas joined, `other`. `quota`: an error of Codex's list (8.2: `quota` by its class, `sign_in` by the measured pair) given as `Unusable {reason, text}` before the failed turn's `TurnEnded`, and at an error reply to `turn/start`; `ask(quota)` writes `account/rateLimits/read`, and `Usable` is given when its reply has `ordinaryUsageAllowed` `true` and at nothing else; `ask` of any other reason writes nothing and returns false; no timer and no schedule. `models(path)`, the one exchange of 5.8, is not in this commit: it has no caller and no checked point, and comes with its caller (N2.6). **The rig for Real cases of the product**: the tests' support runs the Codex adapter with the real core over the real binary's pipes, against the scripted stream, the adapter made directly (the table has no entry until commit 7) | Nothing | T1, T3, T5 to T9, the adapter's half of T12 (T11 and the rest of T12 at the merge) | 950; 900 |
| 6 | `src/adapter/codex/` (`requests.rs`); `tests/codex.rs`, `tests/codex_real.rs` | **Requests** (5.5): the three approvals with their options as the request lists them and their ids; a file's request names its `fileChange` item, whose `tool` row holds the diff, stored once: nothing of it is added to the `request` row or to `pending_added`, and reading it for the card is the page's (N4: A4, P6); a question as a `form`, `holds` true, one whose frame says secret refused; the six kinds refused, each with its own reply, an `other` row and a notice; **the adapter's part of rule E**: each of these answers is a reply, with none to come, so the core settles it at its write; `Resolved` at a `serverRequest/resolved` that names one request, by the set of commit 1 (it ends a request nobody answered); nothing said of a request at an item's end or a turn's end. It keeps, per request, its number, the harness's id and whether a reply was written, and nothing of the item, the turn or the option | Nothing | A1, A2, A5, A8, A10, A11, the two tables of 5.5, R1 to R3, Q5 to Q7 | 250; 600 |
| 7 | `src/adapter/codex/` (`denied.rs`, `mod.rs`), `src/adapter/mod.rs` (the table's one entry, and the number of a request the adapter made of a notification); `tests/codex.rs`, `tests/codex_real.rs` | **`auto`**: the `denied` request (holds nothing, 1 minute, one option, whose payload is the call its answer makes, so the adapter keeps nothing of the card), its answer as our call, with a reply to come, `Resolved` at the reply `{}`, `AnswerRefused` at an error, a timed-out review as a notice. The table's entry `codex`. The tests' binary gets the role "the sidecar's loop with the table's adapter", and **the whole sidecar is run on the real binary** (X1 to X6). The Live cases | Nothing | D1 to D5, S1, X1 to X6, V1 to V4 | 250; 450 |

About 2,000 lines of source in all; commits 1 to 4 are merged. Of what is left the
removal comes first, and commit 5 is the large one. None waits for an answer of the
user's. **Before commit 5 merges the seam is as section 10 has it**: `Adapter::waits`
and the adapter's `timer` go, with `quota.rs`'s schedule (its `waiting` argument, the
30 minutes, the reset time), and `Fact::Quota` and `Fact::QuotaBack` become
`Fact::Unusable` and `Fact::Usable`; `ask` comes; what the present core does with them
until the merge is said under "Whose part is whose". The cases N1 to N9 are the core's and
are built with part (h), in `tests/core.rs`, with the fake adapter and the test's clock.

**The removal, as a list for its implementer** (the decision of 2026-12-06 on answers; one commit, the whole
workspace green). It changes no row's format: the data service gets the answer's result
at another moment. It is made on the present core, and the names below are the present
code's; what of them carries a delivery's result to the data service is replaced by
part (h).

*Goes, in `crates/workriver-sidecar`:*

- `src/adapter/mod.rs`: `Fact::Proved` and `Fact::Unproved`;
  `Adapter::second_marker` and `adapter::second_marker`, whole (6.2).
- `src/core/facts.rs`: the enum `Word` and `Core::word`. `Core::resolved` becomes the
  table's row: with an answer marked, that answer `effect`, and
  `settle(Answered)`; with none, `settle(Withdrawn)` as now. Its branch that sets
  `holds` false and leaves the request open goes. One function for
  `Fact::AnswerRefused`: with an answer marked, `refused` and `settle(Withdrawn)`;
  otherwise a log line.
- `src/core/mod.rs`: the field `doubted` and its insert in `settle_all`; the `doubt`
  parameter of `settle_all` (it is `Gone` at both callers);
  `Core::second_marker`, and the scan for a second marker in `host/tied.rs` and
  `host/ending.rs`.
- `src/protocol.rs`: `Doubt::NoEcho` (nothing but tests ever wrote it). The doc of
  `Done::Answered` says what it now means: the answer's exchange with the harness is
  complete, or the harness said its request is over.
- `src/testing.rs`: the fake's lines `proved` and `unproved`; the scripted process
  no longer writes `proved` after an answer line (a reply-shaped answer is settled by
  its write); the fake's `second_marker` and its `FAKE_SESSION`.
- `Fact::Interrupted` and `Fact::NothingToInterrupt`, and the core's steps on them: a
  stop is `effect` at `Written` or at the span's end, and no reply to an
  interrupt is read for it.
- `src/adapter/codex/VERSION`: the file. Nothing reads it. (Taken out with the Codex adapter.)
- `tests/codex_real.rs` and `tests/codex/`: the runs that set the question feature
  and read `experimentalFeature/list`. No product code calls it.
- `tests/core.rs`: K1, K2, K4, K5, H3 and H7 rewritten to their rows above; every
  assertion of `Doubt::NoEcho`; the cases of a process found by the second marker alone.
  `tests/invariants.rs`: the model's `proved` and `unproved`, and
  `check_answer_evidence` to K6's invariant. `tests/frames.rs` and
  `tests/__fixtures__/frames/to_daemon/outcome_no_echo.json`: the fixture and its case.

*Goes, in `crates/workriver`:*

- Every asker of a second marker: `Runtime::second_marker` (the trait
  in `agents/runtime.rs`, its implementation in `agents/sidecars/mod.rs`, the function
  the runtime is made with, the tests' runtimes in `tests/node/daemon.rs` and
  `tests/process.rs`); the pairs `Runtime::processes` is asked with and the list's
  grouping by them in `agents/mod.rs`; the sweep's look by a second marker for the
  start that is the fence, with its read of the swept start's harness,
  session and version. `Launched.version` stays what the row has and is read by no rule. The cases of a
  process that carries the second marker alone go with it.
- The fake's lines written by hand: `tests/sidecar_delivery.rs` (`row_13`, and the
  random driver, which writes nothing where it wrote `proved`: the answer's own
  result follows its write) and `tests/consumer.rs` (`row_13_an_answer_the_harness_took_is_effect`,
  renamed for what it now shows, and the random play). No source file of `delivery`,
  `inputs` or `agents/seam.rs` changes with the removal.

*Added: the one thing the rule needs that the code does not have* (the mark and
the write done kept apart; and the user's requirement of 2026-12-06 that everything
used of a harness be reachable through ACP):

- `Adapter::answer` says, with the write, whether a reply to it is to come (its
  return value; the fake has both shapes). The core keeps it with the open request's
  answer.
- `Input::Written {entry}`: `host/input.rs`, the thread that writes the harness's
  input, reports each queued write that names an entry when it has written it whole
  (a callback beside `failed`; `host/mod.rs` makes it an input, as it makes
  `InputBroken` of the other). The loop's own `Harness::write` only queues and its
  return says nothing of the write. A write dropped from the queue (the fence of a
  close, a failed pipe, the harness's end) reports nothing. The
  core's one function for it: the entry is an answer marked, without outcome, with
  no reply to come: `effect`, and `settle(Answered)`; anything else:
  nothing.

*Tests added, so that the removal is held:*

- **K2**: an answer is `effect`, at `Written` and not in the step of its
  mark, and that is the same after an item that completed or was declined and after a
  turn that ended `completed` or `interrupted`. Turns red when the outcome is recorded
  before the write is done, or depends on anything read after it.
- **K3**: the mark alone, then the harness's death: `unknown`.
- **K3a**: bytes queued and not written, then the harness's death: no `Written`, the
  mark alone, `unknown`. Turns red when `Written` is given at the
  queueing.
- **K4**: nothing after a close turns `unknown` into `effect`, and no request gets a
  second `settled` row.
- **K6**: the invariant over random histories: `effect`, only in a step of
  `Written` for it or of a `Resolved` of its own request, never in the step of the mark.
- **Data service side**, in `tests/sidecar_delivery.rs` over the fake: an answer written,
  with no further line of the harness: the delivery is `effect` and the approval's row
  `answered`; an answer marked, then the harness's death before the write is done:
  `unknown`, the request `gone`; and the two cases "the last request, across the
  layers" of the product cases.

Commit 5, which is being built, is built without `measured`; what its branch already
has of it goes there, before its merge.

**One case to add** (listed here, not written; a use case on the real binary with the
scripted stream). The others that stood here (Y1 to Y6 and Y8) each widened what an
answer's record might claim, and went with the decision of 2026-12-06 on answers.

| # | Given | The point | What it would change |
|---|---|---|---|
| Y7 | Q2 with a window of several minutes, and a question left open while its turn has further calls queued | Whether the turn ever goes on, or ends, with the question open | The cautious `holds: true` for a question: kept as a finding, or replaced by `false` |

**`leave`, bounded** (6.1 step 4; commit 3). The close has one forced end and `leave`
is inside it: the adapter cannot hold a close. The core gives `leave`'s bytes with the
effect that ends the harness. The host starts step 5's clock when it has them, not when
they are written. **Every byte of them is written by one place, the end's look, right
after its moment**; the effect only hands them to the harness's input, and the end's
first look is due at once. It gives them to the pipe without waiting (the descriptor does not
block) and closes the harness's input as soon as the first of these is so: they are
written whole; the write fails (the harness closed its input: there is nobody to ask);
the harness exits; step 5's first moment comes (1 s: what is unwritten is dropped and
the input is closed as the TERM goes). **One order at each look, the first included,
the deadline first and then the write**: once the leader is gone or a moment said signal,
no byte of `leave` is written (none at all when the close's end began longer ago than the
TERM's time, as when what came before the effect took that long), whether or not the pipe could take more now (its harness read it, or a process
that inherited its read end did); only before that is what the pipe takes written. When the fence cut an earlier write in its
middle, `leave` is not written at all and the input is closed at once: the harness's
next line is already torn, and a `leave` behind it would be read as part of that line.
With no bytes (Codex) the input is closed at once, as merged. After the fence nothing
else is ever written: `leave` is the one write, and it is the host's, not the queue's.
**`leave` starts no deadline and moves none.** The close's one deadline is the one set
when the sidecar's first end began (6.1, step 5), and step 5's clock runs from the
moment step 4 begins (the host has `leave`'s bytes, or with none closes the input), not
from the input's closing: so the input's closing and the TERM can be one moment, and
6.1's "1 s after the input was closed" is corrected to say so. A close that joins an
end already under way (2.8) gives no `leave`: there is no harness left to ask, and it
finishes by that end's deadline, as 6.1 has it.

**New dependencies**, dev-dependencies of the sidecar crate only, merged with commit 4
(the manager judged them by decision 73): `axum`, for the scripted stream (MIT,
maintained, in the workspace already as the machine service's), and `regex` and `sha2`, for the
scrub and the scan of what a failed case may write. Nothing is added to the product.
Turned down: an HTTP server written by hand over a socket, about 150 lines of the same
thing.

**When a case's verdict differs from its version's list**, on 0.174.0 or on a later
version: the run fails and says which point. That is a finding: the manager is told,
and the sentence of this file that rests on the point is corrected in the commit that
changes the adapter for it, or the point's line in the list is, when the list was
wrong. The adapter is never changed to make a case pass.

#### Acceptance

Every clause of 14.1's row for N2.4, as a case, in two tables: the cases that measure
Codex, and the cases that hold the product.

**The use cases, and what 0.174.0 gave** (commit 4, merged; all on the real binary, no
adapter; `tests/codex_real.rs` has each case's doc and `tests/codex/expected.rs` each
point's verdict). M22 to M26 came later and ran on 0.179.0 alone, as their rows
say. The second column is what the case is given; the third is the
verdicts, in the list's words; the fourth is what in this file rests on them. A use
case tests no code of the product, so it has no change that turns it red: its guard is
`every_case_can_fail`.

| # | Given | 0.174.0, or the version the row names | What rests on it |
|---|---|---|---|
| M1 | The handshake with and without `experimentalApi`; `thread/start` and `thread/resume` with `excludeTurns`, in both modes; a command sent for approval | Found: `userAgent` gives the version; a start and a resume give the thread, its model and the mode asked for, and no turns. **Found with `experimentalApi` true and false alike: `availableDecisions`**, the same three | 5.1 (corrected), T1, A1 |
| M2 | 20 turns; then a `turn/start` while a turn runs | Found: always the reply, then `turn/started`, then the echo; the echo 17 to 167 ms after the write (a scripted stream: Codex's own share). Found: the second start's reply names the running turn and no second `turn/started` comes | 5.2, 5.3, T12. The echo names the turn and ends nothing; its times are not what decision 149's hint is set against ([delivery.md](delivery.md) section 10); nothing is built on them |
| M3 | A streamed item of each kind that streams | Found, byte for byte: agent message, reasoning summary, reasoning text, plan. **Command output: the completed item holds the deltas in order, and begins with a chunk that came in no delta.** File change output: not triggered (baseline only) | Decision 99's premise holds for what it was for (the completed item is the whole). 4.1 states the limit for command output |
| M4 | A made-up token in the tool shell's environment at a start and a resume | **Not found**, three points: in neither reply, and in no frame of the resumed app-server | 4.1's sentence. OPEN 16 is not asked |
| M6 | Ten commands, five at once and five after an approval, each writing its own pid and its shell's | **Not found, ten of ten**: `processId` names neither the shell nor the command. Null at `item/started` after an approval | "The command's process" |
| M7 | Two stdio MCP servers of the user's configuration, the marker forwarded to one by the start's configuration; a start and a resume | Found for the forwarded one, not found for the other, at both, by the server's report and by the system's read | 6.2's sentence |
| M8 | An error reply to each request a client can provoke: a question; an MCP form (a decline, and an error); a tool the client registered | Found: the model is given `{"answers":{}}`; the form's server gets a decline both times; the tool's item fails; **the turn completes each time**. `resolved` once before the end: found for the question and the form, **unknown** for the tool. The other four kinds: not provoked, no point | 5.5 "Refused"; R1, R2 |
| M9 | One model step with two commands that need approval | Found: both arrive before either is answered; two ids, two items; each `resolved` names its own | 5.5; A8 |
| M10 | Developer instructions at a start and at a resume; a `turn/start` whose text is a guide and then a delivery, after each | Found: the start's instructions reach the model; the user message is the text, whole, once, after a start and after a resume. **Not found: a resume's instructions reach the model** (after a compaction they do, on 0.179.0: M24) | 5.1's way to give a resumed session its guide; T8, X3 |
| M11 | Every frame of a full run | Found: the largest, a reply to `experimentalFeature/list`, 35,885 bytes, against the line reader's 64 MiB | 4.1's bound |
| M12 | The model's stream answers 429 `usage_limit_reached`; then `account/rateLimits/read` with no account | Found: the echo, then an error classed `usageLimitExceeded`, the turn `failed`. Found: the read is refused without an account | 8.2; T7, T11, X6 |
| M13 | A command approval, answered once with each option offered | Found: exactly `accept`, the amendment, `cancel` are offered. `accept` and the amendment: the item `completed` with the command's own output, the turn `completed`. `cancel`: the item `declined`, no output, the turn `interrupted`. `decline`, `acceptForSession`: not triggered (not offered; baseline only) | 5.5: the options a command's card offers, and that `cancel` stops the turn; A1, A2. Nothing is said of an answer from how its item ended |
| M14 | A file approval under a read-only sandbox: the four options | Found, all four. Accepted: the item's changes name the file with its content, and it is on disk. `decline`: `declined`, not written, the turn `completed`. `cancel`: no `item/completed`, not written, the turn `interrupted` | 5.5: a file's four options; A2, A11 |
| M15 | A permissions approval (the feature `request_permissions_tool` set): a grant for the turn, for the session, a denial | Found, all three: `resolved` once, the turn `completed`, no item. The model's next input has exactly the grant and its scope, or none | 5.5: the three options and the answer's shape; A2 |
| M16 | A command that needs the network under the sandbox (a listener of the test on 127.0.0.1), and the same with full access | `applyNetworkPolicyAmendment` offered: not triggered (baseline only). Found: with no request the sandbox kept the command off the network (exit 7, no connection), and the same command with full access reached the listener | A network amendment's id says its action (`amend_network_allow`, `amend_network_deny`; 5.5, from the schema); its answer is written and recorded as any other |
| M17 | An approval of each kind left unanswered through one window, and through a steer of its turn | **Unknown**, six points: none ended. The steer was answered with the running turn's id | 5.5: what is said of an unanswered request. Nothing is built on it |
| M18 | An `accept` and an interrupt written back to back, both orders, eight runs each | Found, 32 points: in every run `resolved` once before the turn's end, and the item ended `declined` or `failed`, the turn `interrupted`. **One race: a command's `accept`** | 5.5: `resolved` says the request is over and not that the answer was taken, which is why no record claims it (the decision of 2026-12-06 on answers); A5 |
| M19 | A configuration that drops `WORKRIVER_*` and replaces the PATH; the five set at a start and at a resume; a control with nothing set | Found: the five reach the tool, both times; in the control the four are empty. Codex puts a folder of its own before the PATH given | 5.1; T1, C1's reason, X1, X3 |
| M20 | A scripted reviewer denies a command; `thread/approveGuardianDeniedAction` with the assessment built as the terminal builds it; again; with the notice's body unchanged; for an unknown thread | Found, seven points: `{}` both times; the model's next input has one consent after one call and two after two; the unchanged body refused ("unknown variant `unifiedExec`"); an unknown thread refused | 5.5's card; D1 to D4, X5 |
| M21 | A review that times out (its limit 1 s in the temporary configuration) | Found: `timedOut`, the command's item `failed`, no request, the turn `completed` | D5 |
| M22 | A `turn/start` into a running turn: in the middle of what the model says, while it sleeps (`clock.sleep`), while a command runs. By name: `cargo test -p workriver-sidecar --test codex_real -- --ignored m22` | On 0.179.0. Found, five points: the message is in the model's next request and in none before; the echo comes after all the running request said and before the next one says anything; the rest of what the model was saying is dropped and the next request goes at once; the sleep ends for the message ("Sleep interrupted by new input."); a running command goes on to its end and the next request has its output and the message | 5.3; T13 |
| M23 | A thread started with a model; a resume in a fresh app-server that names another; a resume that names none, the configuration naming a third. By name: `… --ignored m23` | On 0.179.0. Found, three points: the reply and the next model request name the resume's own; a resume that names none keeps the one the thread last ran | 5.1; T1 |
| M24 | Two threads started with developer instructions; a resume of one with others, of the other with none; then an automatic compaction. By name: `… --ignored m24` | On 0.179.0. Found, four points: until the compaction every request has the start's alone; after it, in its turn and the next, every request has the resume's alone, or none when none were given | 5.1; T1 |
| M25 | A command that runs longer than the model waits for it, in a turn that then ends and in one the user interrupts. By name: `… --ignored m25` | On 0.179.0. Found, both: the item starts in our thread with one action that gives its words, is open at the turn's end, and completes by the same id when the command ends | 5.2; 3.3 |
| M26 | The model opens a sub-agent (`collaboration/spawn_agent`), the product reading the frames: the sub-agent ends first, a second message waiting; a stop beside its turn and after it; the agent ends first, and the sub-agent asks for an approval and ends after it. And a command sent to the automatic review, with no sub-agent. By name: `… --ignored m26` | On 0.179.0. Found, eight points: each of the sub-agent's frames names its own thread and turn; the waiting message is written at our own turn's end; the stop names our turn, which ends `interrupted`, and the sub-agent's goes on to its end; idle at our own end; the approval comes under the sub-agent's thread and turn, and its command runs at our answer; no turn of ours starts at the sub-agent's end; the review sends nothing of a thread of its own | 5.2; 4.5 |
| Q0 | The model calls each question tool, the feature not set; the asynchronous one also with it set | Found, three points: no request for either; the first is told it is unavailable; the second is accepted and gives the `agentMessage`, with the feature or without | "A model's question"; OPEN 18's fact (the default is off); 5.5 (choice 21 settled) |
| Q1 | The feature set; a question with choices, one with none, a secret one, a blocking one | Found: with choices, the fields as the call gave them, `isOther` true, `isBlocking` false. No choices, and blocking: not triggered (baseline only). **Not found: `is_secret` carried** | Q5, R3; OPEN 23 |
| Q2 | A question, with a command and a message to follow, left unanswered | **Unknown**: within the window no further request to the model and no end of the turn | Nothing is built on it. `holds: true` is a choice (rule C); Y7 |
| Q3 | The same, answered (three runs); the control ended by an interrupt | Found: the further command ran in each answered run, and not in the control. **Not found: a frame, beside `resolved`, that names the answered request or its item** | That no record says the model has the answer; Q6 |
| Q4 | A question still open when its turn completed, answered then | **Unknown**, two points: no turn completed with its question open | Nothing is built on it |

Not a point of any case, and written here so that it is not lost: every start of the
app-server sends `remoteControl/status/changed` with the machine's host name, and
`installationId` is a random id per `CODEX_HOME`. Both are in the frames the product
keeps whole (4.1): the agent's file is local and mode 700, and its `raw` stays on the machine.

**The cases that hold the product.** **Needs**: Core, Lines, Real or Live ("What follows from M"). A Real case names the use case whose given it runs under: the same script and temporary configuration, with the product's adapter in the place of the tests' client. **Turns
red**: the change to the product that the case must catch; each is made by hand once
before the commit is delivered, and the case seen red.

| # | Needs | The case | Holds | Turns red |
|---|---|---|---|---|
| K1 | Core | Each cell of rule E's table: `Written` (for an answer with no reply to come, and for one with a reply to come), each of the two words, the limit, and the harness's death, in each condition of the request | The outcome and the `settled` row of that cell; nothing but a log line in the others | A word about a settled request moves something; an answer whose exchange is complete left without an outcome; `Written` settling an answer whose reply is to come |
| K2 | Core | **An answer is settled when its write is done, whatever comes after.** A reply-shaped answer is read: the mark is committed and the write is among the effects; **before `Written`** an item of the turn completes; then `Written`; then the turn ends, once `completed` and once `interrupted`; then `resolved` | **Asserted after each input apart.** Before `Written`: the mark alone, the request open, `blocked`. At `Written`: `effect`, one `settled` row, `answered`, `pending_settled`; the hold is released (`working` while the turn runs; at its end `idle`, and free). After it nothing of the request or the answer moves: the `resolved` is a log line. **The same outcome whichever way the turn ended** | An outcome recorded in the step of the mark, before the write is done (the mark and the write made one); the end of a turn or of an item settling a request or an answer; an outcome that depends on how the turn ended |
| K3 | Core | **The mark and no more.** An answer is marked; the write fails (`InputBroken`), or no `Written` comes; then the harness dies. And a call-shaped answer: `Written`, no reply, the turn ends, then the harness dies | Open and without outcome until the death; then `unknown` and `settled` `gone` | An answer `answered` by its mark; a call-shaped answer `answered` by its write; a request settled for want of a word |
| K3a | The sidecar's loop, the fake harness | **Queued is not written.** A harness that does not read its input, so that the pipe is full and the answer's bytes stay queued; an answer is delivered; then the harness is killed. And the same with the sidecar killed instead | No `Written` and no outcome while the bytes are queued: the file has the mark alone. At the harness's death: `unknown`, the delivery `unknown`, the request `gone`. At the sidecar's death: the file has the entry begun and no result, and nothing is written of the delivery; the agent's next start on that file ends it `unknown` and states it (4.2), and with no next start the row stays `begun` | `Written` given at the queueing (the loop's own return taken for the write); `answered` replayed for an answer that never left the queue |
| K4 | Core | **Nothing moves what is settled.** An answer settled by `Written`, then a `resolved` and a refusal of the same number; a request nobody answered, `resolved` twice. And an answer `unknown` by a close, then a `resolved` of its number while the harness's lines are still read | One outcome and one `settled` row, as first written; each later word is a log line. After the close the answer stays `unknown` and its request `gone` | A second outcome or a second `settled` row; a word after a close that turns `unknown` into `effect` (the removed late proof put back) |
| K5 | Core | **Which request a word names.** *Two open at once*, with different ids, answered in reverse order, each write then done. *The same harness's id again*: A (`7`) is answered and resolved; B opens with `7` and nobody answers it; a `resolved` of `7`. *Two of one id that both await a reply*: A and B are open with `7`, neither answered; an answer for B is read, then one for A; a `resolved` of `7`; then the harness dies | In the first: each answer line carries its own request's `req` and number and its own payload, and each `Written` gives `effect` and `settled` `answered` to its own request alone. In the second: the `resolved` names B alone (A's was read, so one is owed), and B is `withdrawn`. In the third: no answer line is written for either and neither answer is marked: each is `not_done`, `cannot_read`, at once, never begun; the `resolved` names nothing and nothing is written for it; both requests stay open with no answer written and hold; a second answer read for B gets the same outcome; at the death both are `settled` `gone`, and no answer is `unknown`. Data service side: each answer's delivery is `not_done`, `cannot_read` | A word given to the request answered first; an answer line written while two calls of its id await a reply; such an answer begun, or ended `unknown` at the death; a request found by the harness's id; a `resolved` given to one of two requests that are owed one |
| K6 | Core | The invariants test, with the `evidence` invariant as it now is: an answer is `effect`, only in a step of `Written` for it (no reply to come) or of a `Resolved` of its own request, after that answer was marked, and that step writes the request's `settled` row, `answered`; a request has one `settled` row | Holds over the seeds the merged test runs | `answered` in the step of the mark; two `settled` rows of one request |
| H1 | Core | A request with `holds: false` while idle, while a turn runs, and as the first word outside a span; then a prompt | The state, the span and its count, and `free` are what they were without it; the prompt is written; the request is in `pending_added`; its `turn` is the span it came in, or the last | The predicate dropped in any one of its places (one mutant for each) |
| H2 | Core | Such a request with a limit; the test gives the timer | `request.expires` is the row's time plus the limit; one timer was asked; at it `settled` `withdrawn` and its notice; nothing written to the harness | The timer settles nothing; or writes |
| H3 | Core | A call-shaped answer marked and written (a request with a limit), then the timer, then its reply: once `Resolved`, once refused | The timer does nothing; `answered`, or `refused` with `withdrawn` | The timer settles a request with an answer marked |
| H4 | Core | An answer read after the limit. **The instant, with the test's clock moved past it**: an answer and the timer in both orders; `hello` before any timer, the limit passed while the connection was down; and a timer given before the instant | `not_done`, `request_ended`; one `settled` `withdrawn` and no answer line in both orders; `hello` after the commit of that `settled` row, its `head` including it (the rig checks of every input that no commit follows a `hello`, and that `hello.head` is the last `seq` committed); the early timer settles nothing and asks one timer for what is left. The loop's timer counted from the input that asked for it (`host`'s own test) | The request left open after the limit; an answer written because it was read before the timer; the timer counted from the effect; a `hello` sent before what its input settled is durable |
| H5 | Core | A limit on a request that holds; a request with a limit, and the harness dies before the timer is given; the timer given after the request settled | No timer is asked for the first (a request the harness waits on has none: 4.5); `gone` for the second and the late timer does nothing; nothing for the third | A timer for a request that holds; a late timer settling |
| H6 | Core, as processes | The fake harness opens such a request with a limit of 300 ms, connected, and again with the test's endpoint closed until after it | The `settled` row is in the file without the endpoint; the notice comes with the replay. The test waits for the row, not for a time | The limit counted by the connection |
| H7 | Core | A request that holds, an answer marked, its write done while its turn runs. **With a second request that holds open beside it** | At `Written`: `effect`, `settled` `answered`; the state is `working` and not `blocked`, and the span ends with the turn. With the second: after the first one's `Written` the state is still `blocked` and the span stays open at the turn's end, until the second is settled | An answered request that still holds after its write; its settling releasing another request's hold |
| G1 | Core | A new session with `Launch.guide`; a resumed one whose file has that hash; one whose file has another; one with no file; a resume that came up on another session. **And the read of the file** (`file`'s own test): the guide of the session resumed with 100 and 2,000 earlier prompts of another session, and with 10 and 2,000 later output rows | `launch.guide` for the first; no guide asked for the second; the next prompt carries it and its row has `guide`, for the third, fourth and fifth; the read takes the same SQLite steps in each case and its plan sorts nothing; after that prompt's `effect` (the model's first output) the following prompt carries none; **a prompt that ended otherwise, or was put back to do, leaves the session's guide as it was, and the following prompt carries it again** | The session's guide set at the write or at the echo, and not at the `effect` |
| G2 | Core | No `Launch.guide` | Nothing given, no `guide` in any row | — |
| G3 | Core | A span of two harness turns, each ended with usage and a diff. **And the second never ends**: the close, or the harness's death, ends the span | The `turn` row has the last one's of each. **With the second not ended, the row (`unknown`) has neither** | The first one's kept |
| G4 | Core | `adapter::make` of a name not in the table | The sidecar's start fails with that reason, as the merged code fails a `make`; none | — |
| L1 | Core, as processes | A close; the fake's `leave` writes a line | The fake harness read that line and then its input's end, in that order; with the fake's `leave` empty the close is as merged | `leave` after the input is closed; `leave`'s write dropped by the fence |
| L2 | Core, as processes | **A fake harness that keeps its input open and never reads it**, its pipe full when the close comes; `leave` gives a line. And one with a write cut by the fence in its middle. **And a receiver that reads before the TERM** (`host`'s own test, a real child, the looks given by the test): a `leave` larger than the pipe, partly written; the child reads all the pipe holds; then the TERM's moment, the pipe empty. **And a close whose end began 50 ms more than the TERM's time before its effect** (the same test's way) | The close's outcome comes within the close's one deadline (6.1), by the same steps as with no `leave`; nothing queued before the fence, and no ordinary write after it, reaches the pipe; in the second, no byte of `leave` is written; in the third, the child reads nothing after the TERM's moment and then its input's end; in the fourth, the child reads no byte and then its input's end | The host waits for `leave` to be written; `leave` appended to a torn line; the write before the deadline at a look, the first write included |
| L3 | Core, as processes | A fake harness that has closed its own input before the close | The write's failure ends nothing early or late: the close goes on at once | A failed `leave` reported as a failed close |
| C1 | Core, as processes | **The environment, from the real input**: the sidecar's own process is started with a made-up agent token in its environment and a `launch.json` whose `path` is known; the fake adapter writes the value it was made with to its harness as a line; the fake harness compares that line with its own process's environment and reports, for each of the five names, `equal` or `differs`, and `PATH` whole. **It reports no other value**, so nothing the harness returned holds the token | All five `equal`; `PATH` begins with the sidecar's own directory; the token is in neither `launch.json` nor the sidecar's log, and in no row of the file: none, because neither the host nor the core wrote it and the harness sent none back. The case does not ask that a frame a harness really returned be changed (that is M4, which found none) | The adapter made from the launch alone; the launch's `path` given in the place of the final one |
| T1 | Real (M1's and M19's given); Lines for the failures | A start; a resume. Lines: a resume that fails; **an error reply to `thread/start`**. Real, once: a `config.toml` with `profile =` | `Up` with the session, the model, the version from `userAgent`; `guide` only for the start. **The tool's own output has the five of the value the adapter was made with**, at a start and at a resume, and the mode's three parameters and the guide are in both calls. The failed resume falls back to a new session, `resumed: false`. The refused start: `Failed`, its reason Codex's message, whole | The resume's failure taken for a failed start; the environment or the guide given at the start and not at the resume; a refused start with a reason of workriver's own in the place of Codex's |
| T3 | Lines | A request given twice | One `turn/start` (already held by the core's test; here that the adapter is asked once) | — |
| T4 | Lines (M2's join; the order chosen by the test); the order of 5.2 on the real binary in T2 and T7 | The join (5.3): a `turn/start` while Codex runs a turn of its own, the reply and the echo in both orders. **Real, in T2 and T7**: the frames of the prompt's turn, in the order Codex sent them | The joined message `effect` at the model's first item after the write in the running turn. On the real binary: the reply to `turn/start`, then `turn/started`, then the echo, then `turn/completed` (0.174.0); another order fails the case, and the adapter does not handle it (5.2) | The join named in another turn; a Codex that sends `turn/started`, the echo or `turn/completed` out of that order passing |
| T5 | Lines | A stop: the reply `{}`; the reply "no active turn to interrupt"; the reply after the turn's end; the `turn/start` reply after its turn has ended | No fact of the stop for the first two (a stop's outcome is given at its write, 4.5); nothing runs again in the last two (the turn named once per id). On the real binary a stop is X2 | The late reply names the turn again |
| T6 | Lines | A turn with three usage notifications and two diffs; an interrupted and a failed end | The last of each in `TurnEnded`; its `how` `interrupted`, or `finished` with `why: failed` and the error as a notice | Usage read from `turn/completed` |
| T7 | Real (M12's given); Lines for the reads | The usage error. Lines: `ask(quota)`, then its reply with `ordinaryUsageAllowed` `true`, `false`, null, and an error reply; `ask(sign_in)`; an `account/rateLimits/updated` | `Unusable {reason: quota}` with Codex's text, before the `TurnEnded` of that turn, which is `finished` with `why: failed` and names no reason; the turn, of the frames of an empty failed turn only, is reverted (section 10); the prompt's turn in the order 5.2 relies on (as T2). `ask(quota)` writes one `account/rateLimits/read` and returns true; `Usable` on `true` alone, no fact for the other three. `ask(sign_in)` writes nothing and returns false. The `updated` notification gives no fact | The reason carried by the turn's end; `Usable` from a window below 100, a reset time that has passed, a refused read or the `updated` notification; a read written without `ask` |
| T11 | Lines, the Codex adapter and the real core of part (h), the clock moved by the test; **built at the merge** | **The look once a minute, on Codex** (8.2). A message's turn fails with the usage error before any item of the model; the minute, three times: the read answers `false`, then is refused, then answers `true`. And the same with a second message to do behind the first | The entry is to do again and stated so; `unusable` then `turn_ended`; no `turn/start` while the note stands. At each minute one `account/rateLimits/read` and nothing else. At `true`: `usable`, and one `turn/start` whose `clientUserMessageId` is the first message's id; the second follows by the ordinary order | A `turn/start` written at a minute for `quota` (tried in the place of asked); the note ended by the timer; the message ended `no_output` or `effect` at the failed turn; a new id for the message written again |
| T12 | Lines through the adapter and core | **What ends a message** (5.2, decision 180). The `turn/start` reply, `turn/started` and echo, then the turn ends with no output. Try each model item. Try both tool calls reported only as requests with a matching, missing, empty or different `turnId` and with or without a later item | The reply and echo name the turn and end nothing. Without output the turn ends the message `not_done`, `no_output`. A question or permissions request naming a turn gives `ModelOutput` for it before `Request` or the facts of a refusal. The first output in the message's turn ends it `effect` once, even if nothing follows before the turn ends | Counting the `userMessage`, command or file approval, automatic denial card or request without a turn id as output. Another turn's output ending the message. A later item or the turn's end settling it again |
| T13 | Real (M22's given, the model's answer two commands), on 0.179.0; Lines for the order the test chooses | **A message the agent asked for** (5.3), written while the first command runs. By name: `cargo test -p workriver-sidecar --test codex_real -- --ignored t13` | Written at once; one harness turn, one span; `effect` once, at the model's first item after its echo, though the second command starts between its write and its echo | Held for the turn's end; `effect` at the second command |
| T14 | Real, on 0.179.0; Lines for the two forms, the refusal and a sub-agent's compaction | **The sentence after a compaction** (5.4): a thread started and one resumed, compacted before a turn's first request and between two commands; then a turn whose end Codex has written before the compaction is read. By name: `cargo test -p workriver-sidecar --test codex_real -- --ignored t14` | One `turn/steer` at the item's end, of its thread and turn; the sentence in a later request of the turn, the first after the compaction told apart and no order claimed; the guide in each; the echo's frames kept; one harness turn, `effect` once. In the turn that ended: refused, written once, shown nowhere, and the next message has its effect | Written as a message of its own, at the item's start, twice for two forms of one compaction or again after the refusal; the echo taken for output |
| T8 | Real (M10's given) | The guide put before a prompt, after a start and after a resume | One `turn/start`; at the stream's receiving end the model's user message is the guide and then the delivery's text unchanged, once | The guide given at a resume as `developerInstructions` alone |
| T9 | Real (M3's given); Lines for what the binary does not send | A turn with an item of each kind that streams, and a command. Lines: a line that is not JSON; a notification the adapter has no kind for; an `agentMessage` with `delivery: "async"` | The rows of 4.3; **no `pid` in any `tool` row**; every line in one `raw` or, a delta, in none; for the command's output the `delta` rows lack the first chunk and the completed row has the whole. The unknown line: an `other` row and no failure. The asynchronous question: a `message` row with its `questions`, and no request; any other message's row has none | A delta that keeps its frame; a `pid` taken from `processId`; a request opened for an asynchronous question |
| A1 | Real (M13's given); Lines for the two the binary does not give | A command approval. Lines: `availableDecisions` absent; an option the adapter has no id for | The options are the three the request lists, with the ids of 5.5; the answer written is the option's payload as it came. Absent: the four of a file. No id of ours: `other:1` | A payload rebuilt from the id; a `decline` offered that the request did not list |
| A2 | Real (M13's, M14's and M15's given) | **Each option a request offered, answered once**: a command's three, a file's four, the three of `permissions` | The answer written is the option's payload as it came (for `permissions`, `{permissions, scope}` as 5.5 has it). **Settled when the write is done**: `effect`, one `settled` row, `answered`, the delivery `effect`; from it the agent is not `blocked`. Codex's `resolved` after it is a log line. The item's end and the turn's end are rows of the output, for a `cancel` too, whose turn ends `interrupted` | A word said at an item's end or at a turn's end; an outcome that differs by option |
| A5 | Real (M18's given); Lines for the order the binary did not give | **An answer and a stop of ours in one turn.** Real: a command's `accept` and an interrupt, both orders of writing. Lines: the interrupt's `resolved` read before the answer (the answer is then `not_done`, `request_ended`) | Where the answer was written: `effect`, `settled` `answered`, at its write, in every run, **though the item ended `declined` or `failed`**: the output's rows say that, and the record of the answer does not. Lines: `withdrawn` at the `resolved`, and the answer never marked. The stop: `effect` at its write (4.5), in all | An answer put `unknown` because a stop was written too, or because its item was declined; a request settled by its turn's end |
| A8 | Real (M9's given) | Two approvals open at once, answered in reverse order | Each reply is addressed with its own request's id and built from its own option; each write settles its own request, and each later `resolved` names its own and is a log line | A word given to the request answered first |
| A10 | Lines | **One harness's id, two requests of one start** (K5's histories on the Codex adapter): the first answered and resolved, a second with the same id answered, then a `resolved` of it; two of one id with neither resolved, then a `resolved` of that id; two calls of one id, neither answered, and an answer for the second | `Resolved` carries the second's number, and no word is said of the first. No word at a `resolved` that two are owed. No write for an answer whose reply could not name one call: `not_done`, `cannot_read`, no mark | A request found by the harness's id; a reply written when two calls of its id await one |
| A11 | Real (M14's given) | A file approval | The `request` row names its `fileChange` item, and that item's `tool` row holds the diff; the `request` row has no diff of its own | The request naming another item; a diff of the request row's own |
| **The two tables of 5.5** | Core and Lines | **The answer's table** of 5.5, each row through the real core: the write done, `Resolved` for a call's reply, `AnswerRefused`, a close and the harness's end. **Between the mark and the write done**, a death: the mark alone. **The request's table**, apart: each of its four states from what settles it | The answer's result is its entry's; the request's state is its own row, whatever the answer's result was. A refused answer's request is `withdrawn` and no card is pending. At a death: an answer begun is `unknown`, its request `gone` | A request's state taken from the answer's result; `withdrawn` written over `gone`, or `gone` over `answered` |
| **The last request, across the layers** (inputs.md 2.3) | Machine service (14.1.2's kind), the fake harness | (1) The user approves the team's finish. The harness gets the answer and the command arrives before the consumer applies the report. (2) The same with a second blocking request unanswered | (1) The finish goes through. On the report, with no further line of the harness, the request is `answered`, the card closed, "needs you" without it and the agent no longer `blocked`. (2) The first card closes the same way. The second holds back the finish while it needs the user and keeps the agent `blocked` until it settles | An approved command refused for its own request, or one answer releasing what another request holds back |
| R1 | Lines | Each of the six refused kinds, and a method not in the schema | **What they have in common**: a reply is written before the next line is read; an `other` row; a notice with `show`; no request opened, the state not `blocked` | A refused request opened; no reply written |
| R2 | Real (M8's given) | An MCP form; a call of a tool the test registered | The form: the result `{action: "decline"}`, its server gets the decline, the turn completes. The tool: a JSON-RPC error, its item fails, the turn completes | An error written to an MCP form |
| R3 | Lines (shapes: Q1's, `isSecret` set) | A question with one question marked secret | Refused as R1, by an error. No `request` row. The model's call still ends the message in its turn with `effect` | A secret question shown |
| Q5 | Real (Q1's given) | A question as a request | `form` as 5.5; **`holds` true, by the adapter's choice**: the agent is `blocked`; an answer `{<id>: [text]}` is written as `{answers: {<id>: {answers: […]}}}`; `other` true where `isOther` | `holds` read from `isBlocking` |
| Q6 | Real (Q3's given) | A question answered; the control, ended by a stop of ours with no answer | At the write: `effect`, `settled` `answered`, the agent `working` while the turn goes on. The control: `withdrawn` at its `resolved` | A question's answer left begun after its write; a question settled at its turn's end |
| Q7 | Lines | **The history of rule E**: a question nobody answers while items of its turn start, the turn completes, and no `resolved` comes; then an answer | Step by step as the history: the request open and the agent `blocked` through the items and the turn's end; at the answer's write `effect` and `settled` `answered` | A question settled or its agent freed by an item or a turn's end; an answer refused because the turn went on |
| D1 | Real (M20's given) | The denial | A request `denied`, `holds: false`, `expires` 1 minute, one option `approve_retry`, `summary` the command, `why` the rationale, `item` the target, or none | A second option; `holds` true |
| D2 | Real (M20's given) | The answer, `{}` | The answer is a call: nothing at its write; `Resolved`, by the reply to it: `effect`, `settled` `answered` | — |
| D3 | Core; and Lines | **An answer delivered twice** (the delivery given again) | One call written | — (the core's rule; on the real binary it is X5) |
| D4 | Lines (shapes: M20's refusal) | An error reply | `AnswerRefused`: the answer `refused`, `settled` `withdrawn`, the error a notice | "In doubt" for an error |
| D5 | Real (M21's given) | A review that timed out | A notice; no request | A card for `timedOut` |
| D6 | Real (no model: `thread/start` and the call); and Lines | The call the adapter builds for a denial of each of the schema's seven actions, written to the binary | `{}` for each but `writeStdin`, which 0.174.0 refuses (5.5, not verified) | The action's `type` or protocol left in camelCase: "unknown variant" |
| X1 | Real, the whole sidecar | A message to an agent on the real binary, **the sidecar started with a made-up agent token in its own environment**: a prompt; a command the scripted model asks for that prints the five variables | The prompt's entry `effect` ([delivery.md](delivery.md) section 5), the turn's end, `state idle`, in the order the notices give; **the command's output has that token, and a `PATH` in which the sidecar's own directory stands before the launch's entries (after whatever Codex itself puts first: M19)** | The adapter's environment not the host's |
| X2 | Real, the whole sidecar | A stop mid-turn; a close mid-turn with a tool running | The stop is `effect`, at its write; the turn's end is the harness's own word; the close's outcome lists the tool's shell `ended` | — |
| X3 | Real, the whole sidecar | The sidecar killed mid-turn with a request open (a question, the feature set: under `auto` no approval reaches the client), its harness exiting at its input's end; start 2 on the same file and session, **its `Launch.guide` another than start 1's**; then a prompt to it, whose turn runs a command that prints the five and completes | It resumes the thread, `resumed: true`. In the first model request of start 2, the old question's `function_call` is followed by a `function_call_output` with the same `call_id`. **Bounded by that interaction and not by a silence**: in everything read up to the end of that turn, the old request was not asked again. The model's input for that turn, at the stream's receiving end, has one user message: the new guide and then the delivery's text unchanged; the prompt after that one's `effect` carries none. The command's output has the five | The environment not set at a resume; the guide not given, or given as `developerInstructions` alone |
| X4 | Real, the whole sidecar | `auto`: a denied command; nobody answers | The card is open while the turn goes on and the agent is not `blocked`; `withdrawn` at the limit, the real minute: the adapter is made by the table, and no knob is built for a test | — |
| X5 | Real, the whole sidecar | `auto`: a denied command, answered; the test's endpoint drops the connection before it has read the entry and gives the same answer again at the `hello`; then a prompt | The model's input for that prompt, at the stream's receiving end, carries one consent; one call is in what the sidecar wrote | A second call for a request given twice |
| X6 | Real, the whole sidecar (M12's given) | **The harness cannot be used, end to end.** A message to an agent whose model's stream answers 429; the look at the core's real minute, as X4's limit | At the test's endpoint: the message's `entry` begun, then to do; `unusable` with reason `quota`, then `turn_ended`; `hello.unusable` after the endpoint drops the connection. At each look one `account/rateLimits/read`, refused for want of an account: the note stays and no second `turn/start` is written. That the read says yes on an account is V1's | The message ended at the failed turn; a prompt written while the read does not say yes |
| N1 | Core | **A turn that fails "cannot be used now" before any output.** A message is begun; `Echo`; `Unusable {quota}`; `TurnEnded` failed. A second message is to do behind it. Once more with `sign_in`. **Once more with the write itself answered so**: `Refused` whose error the adapter names "cannot be used now" (`Unusable` first), and no turn | The entry is to do again in each, the refused write too (not `refused`), in the transaction that sets the note, and stated (`entry`, to do); the frame `unusable` with the reason comes before `turn_ended`; the agent is `idle` and not free: the second message is not begun. No result was written for the entry | The message ended `no_output`, `refused`, `effect` or `unknown`; `turn_ended` before `unusable`; a message begun while the note stands; the begun mark left on an entry put back |
| N2 | Core | **Asked, where the adapter has a read.** The note stands for a reason the fake adapter answers `ask` with true; a message is to do; the test gives the minute's timer three times, and the adapter gives `Usable` after the third only | At each minute `ask` is called once and no prompt is written. At `Usable`: the note ends, `usable` is stated, and the same message (its id) is begun again, first by the order of the two numbers. One timer is asked at a time | A prompt written before `Usable`; the note ended by a timer; `ask` called with no timer and no arrival; another message begun first |
| N3 | Core | **Tried, where it has none.** The same with `ask` answering false. The first try's turn fails so again; the second gets through (`ModelOutput`) | At the minute the first to-do message by the order is begun and written, and `ask` wrote nothing. After the failed try: to do again, the note stands, no second `unusable`, **and nothing is written before the next minute** (the failed turn's own end, and every other event but a message's arrival, asks and tries nothing). After the second: `effect` at `ModelOutput`, the model's first output; the note ends there and `usable` is stated; the next message follows when the agent is free | Every to-do message written at one minute; a try at the failed turn's end; a second `unusable` for a note that stands; the note kept after the model's first output; the note ended at an echo or a turn's end without output |
| N4 | Core | **Nothing to do, nothing asked.** The note stands and no message is to do; the minute, twice. Then a `give` with a message, between two minutes. Then a `give` that repeats that message (a reconnect), between two minutes | No `ask` and no write at the minutes. The message is asked (N2's adapter) or tried (N3's) in the step that read the `give`, not at the next minute. The repeated one is no arrival: its entry is stated again and nothing is asked or tried | A read or a prompt with no message to do; a message that waits for the minute; a read or a try at a delivery the file already had |
| N5 | Core | **A stop, an answer and a close while the note stands** ([delivery.md](delivery.md) N5). A request the harness waits on is open from the failed turn; an answer to it; a stop that names the failed turn; a close | The answer is begun and written, and settled by rule E; the stop ends `not_done`, `turn_ended`; the close is begun at once, and the to-do message stays to do across it | Any of the three held back because the agent is not free |
| N6 | Core | **The failure after the model's output.** A message is begun; `ModelOutput`; then `Unusable` and `TurnEnded` failed. Then the minute | The entry ended `effect` at `ModelOutput` and stays so; the note is set and `unusable` stated; nothing is to do again, so the minute asks nothing (N4) | An ended entry put back to do; a read made for a message that took effect |
| N7 | Core | **`hello` says it.** The note stands; the connection is lost and made again, once before the `unusable` row was acknowledged and once after. Then the note ends while the connection is down. **Then a new start** of an agent whose row carries the fact (its sidecar died, or it was closed and resumed) | `hello.unusable` is the reason and `hello.state` is `idle` both times; the `unusable` event is sent once (by the position, 3.5), so nothing is told twice. After the note ended: `hello` has no `unusable`, and `usable` is replayed by the position. The new start has no note: its `hello` has no `unusable`, and the data service empties the fact from that `hello` alone and tells nobody (what a `hello` states holds, runtime.md 12.3, S1) | The note forgotten at a reconnect; `unusable` sent again for a note that stands; the fact left on the row after a `hello` without it; a note read by a new start from the start before |
| N8 | Core | **A turn that ends with no output.** A message is begun; `Echo`; `TurnEnded`, once `finished` and once interrupted, with no `ModelOutput` and no `Unusable` | `not_done`, `no_output`, with the turn; the next message is begun when the agent is free | The message `effect` at its turn's end, or left begun |
| N9 | Core | **The echo alone ends nothing.** A message is begun; `Echo`; then the harness dies. And: `Echo`; nothing for longer than any bound of the test's clock; then `ModelOutput` | First: `unknown` at the death; the entry's turn is the one the echo named. Second: begun the whole time, with no timer asked for it; `effect` at `ModelOutput` | `effect` at the echo or at the write's end; a time limit on a begun message |
| V1 | Live | The handshake, `model/list`, `account/rateLimits/read` | As 5.1, 5.8, 8.2, for the account | — |
| V2 | Live | One prompt, with usage | T6 on a real model | — |
| V3 | Live | One stop mid-turn; one resume after a kill | As X2, X3 | — |
| V4 | Live | One approval a real model asks for, declined | As 14.2 | — |

**The clauses of 14.1's row, against the cases.** A request that holds nothing: H1.
Its limit: H2 to H6. The completed item's
frame: M3. The replies and the environment: M4; the environment in a real tool: M19, T1,
X1, X3. A question by the adapter's word: Q5, Q6, with K1. The retry action against the
real binary: M20 and D1, D2 (the call's shape, `{}`), X5 with D3 (one write for an
answer delivered twice), D4 (the row's "an error reply cannot be confirmed" is older
than 5.5, which holds: `refused`), M21 with D5 (a timed-out review). `processId`: M6, which found it is no process id; T9 holds that none is
mapped. The row's "the mapping as a contract test for each kind of request and each
option, each row of 5.5's matrix" and its "cannot be confirmed unless an effect proves
it" are void (the decision of 2026-12-06 on answers): what each kind offers and how its answer is written is
M13 to M15 with A1 and A2, and an answer's record is the two tables of 5.5. An answer
and a stop of ours in one turn: M18, A5. The frames after an
answered question: Q3, Q6. The effect of a refusal: M8, R2. The marker on an MCP
server: M7. No
second write: T3, D3, X5. The join: M2. An answer racing an interrupt (one race, a command's `accept`), and a late
`resolved`: M18, A5, with K2 in the core; which request a `resolved` names:
K5, A10. An unknown request refused: R1, R2.
The 429: M12, T7, N1, N6; the look once a minute, asking by the read or trying with
the message: N2 to N4, T11, X6; what acts meanwhile: N5; `hello.unusable`: N7. What
ends a message: T12, T13, N8, N9. The sentence after a compaction: T14.
What the model is actually sent as
developer and user content: M10, T8, X3. Usage from its notification: T6. `leave`: L1 to
L3. The way for `guide`, `usage`, `diff`, `expires`: G1 to G3, H2.

#### Corrected by this slice

| Where | Says | Becomes | By |
|---|---|---|---|
| 4.5, the state | "`blocked` while any request is open" | "…while a request the harness waits on is open": not one that holds nothing | Commit 2 |
| 4.3, `pid` | "By the adapter, whenever the harness's frame has one" | "…when the harness's field was shown to be the system's process id. Codex's `processId` was shown not to be (M6): the Codex adapter writes none" | Commit 4 (the finding), commit 5 |
| 6.1, step 4 | `leave` with no bound stated | "`leave`, bounded" above | Commit 3 |
| 6.1, step 5 | TERM "1 s after the input was closed" | "1 s after step 4 began": the host had `leave`'s bytes, or with none closed the input. For Codex the two are one moment, as measured | Commit 3 |
| 6.1, step 5, a close taken while the end of 2.8 runs | Nothing of `leave` | It gives no `leave`, and the deadline it finishes by is that end's, which neither it nor `leave` moves | Commit 3 |
| Section 10's sketch | `Fact::Withdrawn`; `ItemStarted` absent there, present in the code; the words about a request with the harness's id, `Asked` with no number and `HarnessRequest` with none; `prompt` without the guide; an adapter made from the launch alone | The trait as commits 1 to 3 and the removal leave it | Commits 1 to 3 |
| 14.1's row | "the core settles an answer by `Proved`, `Resolved`, `Withdrawn` and the harness's death alone" | The two words of rule E | Commit 1, commit 5, commit 7 |
| 5.1 | `adapter/codex/VERSION` "shown on the machine page"; `availableDecisions` "exist only" with `experimentalApi` | There is no such file: nothing reads the version ("The version"). The list of decisions comes with the capability and without it (M1) | The removal; commit 5 |
| 5.5, a model's question; 14.1.3, rule C | "`holds` as `isBlocking`" | `holds` is true for every question, as the adapter's cautious choice; the field is not read (it was `false` in every frame). The history of a harness that goes on with a request open is kept, with `holds: true` | This revision; commit 6 |
| 5.5, a command's options | "Absent: `accept`, `acceptForSession`, `decline`, `cancel`" as the usual case | The request lists them, and on 0.174.0 lists no `decline` and no `acceptForSession` (M13): the card has none | This revision; commit 6 |
| 14.1.3, rule M and every "recording", "Replay", `recorded/`, `made/` | Kept frames as the evidence, replayed by the tests that need no binary | The use case is the evidence; nothing is kept; the kinds Core, Lines, Real, Live (decision 167) | This revision |
| 14.1.3, OPEN 15 | A question that does not stop its agent and that nobody answers | Not asked of the user: every request for user input is given as one the harness waits on, by choice, and the history of rule E says what follows if the harness goes on; the asynchronous one is a message (5.5) | This revision |
| 4.1, a streamed delta | "The completed item's frame has all that its deltas streamed" as the whole of it | So it is; and for a command's output the completed item has more: a first chunk that came in no delta (M3) | This revision |
| 5.5, a file's request; 14.1.3, commit 6 and A11 | The diff "copied into the `request` event" | Stored once, in the item's `tool` row; the request names its item; nothing is added to the `request` row or to `pending_added`; reading it for the card is the page's (N4: A4, P6) | Commit 6 (the manager's answer to the plan check) |
| 14.1.3, X4 and X6 | The limit and the look "set short by the test through the adapter's (the core's) one constant, as a parameter of its constructor" | The real minute: the whole sidecar's adapter is made by the table, and the core's minute is a constant; a knob for a test is not built | Commit 7 |
| 14.1.3, commit 7 and "What this slice changes in `crates/workriver`" | "The line where the runtime is made" | There is none before the cutover: the sidecar with the table is run by the tests' role alone; commit 7 changes nothing in `crates/workriver` | Commit 7 |
| 14.1.3, "What follows from M" | A Real case of the product runs the product's calls unchanged | For an approval's given, the test changes the reviewer (and the sandbox) of the product's `thread/start` on its way: under `auto` no approval reaches the client | Commit 6 |
| 5.5 (the observations, an option's line, `unknown` at `Unproved`, a late proof); 14.1.3, rule P and "The version"; 6.2, 6.3, 6.4 and 14.1.2, where a second marker was asked | An answer's record claims what was observed of the thing its request names; nothing is concluded on a version the cases were not run on | **workriver does not verify what the harness did with an answer.** Its record is: not written, and why; written, and the request then over; refused. A request ends at the harness's word. Nothing reads the version | Decision 169; the removal |

#### Not in N2.4, and whose it is

| | Whose |
|---|---|
| The data service's record of a request, an answer made from the user's act | `inputs`: N4's slice A2 |
| The cards, their texts by `kind`, "when it ends" | The page: N4's slice P6 |
| A request through the card to a real Codex and back | N2.5 |
| The agent's row while its harness cannot be used (runtime.md section 6), its message, the reminders, harness detection and the caller of `models` | N2.6 |
| The case table's cells end to end with both services; the file's size with `raw`; a sidecar's memory | N2.7 |
| The product's `workriver host`, which calls `host::run` with the table | The cutover |
| The guide's text and the machine service's writing of `Launch.guide` | [agents-cli.md](agents-cli.md) section 5.1, one guide per role |
| Linux | 14.2, on EC2, with N2.3's and N2.7's |
| An MCP form answered; history read to settle anything (5.6); `harness check` | Not planned |
| Claude | N3 |
| Where the reminder that Codex's question feature is off is shown, whether it comes under "needs you", and its sentence in the page's three languages (decision 165) | The page: N4. The machine's service gives the value on the machine's Codex row |
| The conversation card of `request_user_input_async` | The data service and the page ([chat.md](chat.md) section 7, [page.md](page.md) 8.4), from the `message` row N2.4 gives (5.5) |
| A workflow that installs each Codex version and runs the use cases | After the cutover to main (decision 168) |

#### Limits stated, not asked

- **The use cases show one version on one system**: codex-cli 0.174.0, macOS arm64. A
  Lines case is evidence of the adapter's rule, never of Codex. **Nothing in the
  product reads Codex's version** ("The version"): on a version the cases were not run
  on the adapter does what it does on 0.174.0, and what tells of a difference is a run
  of the cases against that version. Linux: not run (14.2).
- By which way Codex's terminal showed the question the user saw on 0.173.0 is not
  shown by any case, on any version.
- **An answer's record says that its exchange with the harness is complete (for a
  reply: that its write is done), and nothing of what the harness did with it**
  (the decision of 2026-12-06 on answers). A
  command accepted in a race with a stop reads "answered: run it" while its item, in
  the agent's output, ended `declined` (M18). What came of an answer is read in the
  agent's output and in what the agent delivers.
- **A question's agent is shown as waiting for the user by choice, not by a finding**
  (`holds: true`): if Codex goes on with a question open, a working agent is shown
  `blocked` until the request ends (the history of rule E).
- **A `serverRequest/resolved` that never comes** leaves its request open, its agent
  `blocked` and a written answer "in progress" until the harness ends. Nothing stands
  in for the frame.
- "Unknown" and "not triggered" are findings, and this file holds some: an approval
  left unanswered for longer than one window (M17); a question's turn that ends with it
  open, and an answer after that (Q2, Q4); a registered tool's `resolved` (M8); a
  command's `decline` and `acceptForSession`, the network amendment, a blocking
  question, a question with no choices, a profile (baseline only). Nothing is built on
  any of them.
- **A command's output, while it streams, lacks its first chunk** in the `delta` rows
  (M3); the completed item's row has the whole. An item that never completed (a turn
  cut by a crash) has only what its deltas carried.
- **After a crash, a process of a Codex agent that carries no marker readably is not
  found** ("The command's process").
- **A question the model marked secret arrives unmarked** on 0.174.0 and is shown and
  stored like any other (OPEN 23).
- **A start that Codex refuses fails with Codex's own sentence as its reason**,
  whatever it is (5.1). The two refusals seen were of temporary configurations that
  selected a profile; whether every such configuration is refused is not a checked
  point. workriver changes no file of the user's.
- The scripted stream is not a model: what a real model does with a decline, a consent
  or an answer is seen only in the four Live cases, once each. Nothing shows a real
  subscription running out (14.2).
- Whether the question feature is on is read from the user's Codex configuration when
  the machine's service starts. A project's configuration or a managed requirement can
  give one thread another value, and nothing reads those.
- The cases are run by hand until a CI runs them (decision 168; the suite's workflow of
  2026-12-09 does not): between a change of
  the installed Codex and the next run, nothing has compared that version with a list.

#### Questions for the user and decisions

Each is a choice the user sees or must make. The numbers go on from 14.4's. Each option
says what it costs against what he has already decided.

**Asked by the revision made after the measuring** (21, 22, 23 and 25, of which 21 and 25 are settled; 20 and 24 were
withdrawn with the decision of 2026-12-06 on answers and are listed under "No longer to be asked"). Each is
written so that it can be read without the rest of this file.

| # | The choice | Options, and what each costs | Recommended | Can the build go on without it |
|---|---|---|---|---|
| 21 | How should the user answer an asynchronous Codex question? | **Decided by the user on 2026-12-13.** Keep a conversation card with the options. A choice or typed reply sends an ordinary message. No blocking request or entry under “needs you” | See 5.5 and page.md 8.4 | N2.4 records the message. The card is the data service's and the page's |
| 22 | **When Codex asks you to approve a command, it no longer offers "decline".** On 0.174.0 the choices are: run it; run it and always allow this kind of command; cancel. Cancel **stops the agent's whole turn**. (For a file change Codex still offers a decline that lets the agent go on.) You decided on 2026-11-29 that the card shows what Codex offers | (a) **Show the three, and say plainly what cancel does**: "Stop the turn". Afterwards the card says "answered: stop the turn"; what the turn then did is in the agent's output. To refuse and let the agent try something else, you cancel and then send it a message. Nothing to build but the wording. (b) **Add a "decline" of workriver's own**: workriver cancels and then sends the agent a message "the user declined this command; go on another way". Cost: two actions that can each fail on their own, a message you did not write sent in your name, and a button that does not do what the same button does on a file card | (a) | Yes |
| 23 | **A question the model marks "secret" reaches workriver unmarked.** You decided (decision 91) that a secret question is refused, because an answer is stored. On 0.174.0 Codex drops the mark before it sends the question, so workriver cannot tell a secret question from another: it would show it, and store what you type | (a) **Accept it as a stated limit**: the card says, on every question, that the answer is stored; you do not type secrets into it. Cost: decision 91's protection does nothing on this version. (b) **Refuse every question** until Codex carries the mark. Cost: the question card you asked for does not exist for Codex agents. (The question feature is off by default in Codex and workriver does not turn it on, so today this concerns only a user who turned it on himself) | (a), with the sentence on the card | Yes |

**Settled** (14, 17, 18, 19 and 25, each by a decision of the user's; each row stays here as
the record of what was chosen between):

| # | The choice | Options, and what each costs | Recommended | Can the build start without it |
|---|---|---|---|---|
| 14 | **Settled by the user's decision 163**: the tests that need the real Codex, the Live cases included, are run directly when they are needed, without asking the user each time. The row as it was asked: **The four Live cases use the user's Codex login and a few model turns** (about six turns in all, small). The login would be read from the user's own Codex directory into a temporary one for the run and removed after it; nothing else of that directory is read | (a) Run them once, at the slice's end, when the user says so. Cost: those turns of his subscription, and his login copied for the run. (b) Not in N2.4. **This puts off the verification against a real account itself**, not only its place: N2.7 runs a scripted Codex (14.1) and shows nothing of an account. N2.4 is then delivered with "the account: not verified" (the handshake, `model/list` and the rate-limit read for a real login, a real model's approval), until some later run is asked for. (c) The user runs the one command himself and gives the output. Cost: his time; nothing of his is read by an agent | (a). N2.0 did the same for one turn | Yes: commits 1 to 7 need no account; only V1 to V4 wait |
| 17 | **Settled by the user's decision 162: (a).** The user updated Codex himself before commit 4; the installed version is codex-cli 0.174.0, and commit 4 measures it. The measurements taken on 0.172.0 (N2.0 to N2.3) are not carried over. The row as it was asked: **Which Codex version N2.4 is measured on.** It is one version: the one installed when commit 4 runs. What decides it is which version his agents are to run on: what is concluded from a measured behaviour (the rows of proof, the two findings that name a process) is concluded on that version alone, and what a question does is shown for that version's app-server alone. 0.172.0 is installed; the question that does not stop its agent was seen in the terminal of 0.173.0. The user updates Codex himself; no agent does | (a) The user installs the version he means to run, 0.173.0 or later, before commit 4. The Q cases then show what that version's app-server gives a client. **They do not show by which way the terminal showed him that question**: no case goes through the terminal, and that stays "not verified" either way. Cost: the measurements N2.0 to N2.3 took on 0.172.0 are not carried over; commit 4 takes its own on the new version in any case (rule M). (b) Commit 4 runs on 0.172.0. Cost: the four questions are answered for 0.172.0's app-server only, and once he updates, his agents run on a version nothing was measured on, with every approval answer "cannot be confirmed" (decision 161), until the Real cases are run again. **Not an option of the same size** (the words of the question as it was asked then, before decision 167; kept as history, and no recording is made now): both versions, each with its own recordings and its own Real run. That is supporting a second version, which nothing asks for today; it would be added scope | (a) | Yes for commits 1 to 3; commit 4 waits for the version to be the one he wants |
| 18 | **Settled by the user's decision 164: (a).** workriver sets nothing of Codex's question feature in N2.4; it may be asked again after Q0. The row as it was asked: **Whether workriver's Codex agents may ask questions at all.** N2.0 was sent one with Codex's question feature set at the thread's start; workriver does not set it (5.5). **What Codex does with the feature not set is not known**: Q0 records it, and this row then says what a user gets by default | (a) As now: the user's configuration decides. Cost against decision 91: the card he asked for appears only where his configuration makes Codex send a question; whether that is every user or only one who set the feature is Q0's finding. (b) workriver turns it on for every Codex agent, once the card can be answered (N2.5). Cost: workriver sets an experimental feature of Codex that the user did not set; and every agent can then open a question that stays pending, with what OPEN 15 says of that | (a) for N2.4: it sets nothing, whatever Q0 finds. (b) is to be decided after Q0, and with OPEN 15 if that comes to be asked | Yes |
| 19 | **Settled on 2026-12-05 by the user's decision 161: (a), the cautious mode. Lifted by the user on 2026-12-06** («去掉»), with the proof of an answer that it guarded (the decision of 2026-12-06 on answers; "The version"). The row as it was asked: what an answer to an approval shows on a Codex version nobody measured: (a) cautious, "cannot be confirmed" until the cases are rerun and workriver rebuilt; (b) compatible, the rows of proof used on every version | — | — | Settled then, lifted since |
| 25 | **Settled by the user's decision of 2026-12-06 («b»)**: which processes a dead start left is not judged from the rows it wrote in the agent's file. `harness.json` and `launch.json` are records of processes and are read as before. After a crash what a start left is found by workriver's marker, or by the `harness.json` record, and nothing replaces decision 97's tie. The row as it was asked: **After a crash, workriver can find fewer leftover processes of a Codex agent than planned.** You decided (decision 97) that workriver notes the process id of each command Codex runs, so that after a crash it can end what those commands left running. Codex's number turned out not to be a process id, so that cannot be done. What still works: workriver's own tag in each command's environment, which finds a command and what it started, unless a program wiped its own environment. An ordinary close is not affected | (a) **Nothing replaces it for now.** After a crash, a leftover that carries no tag is not listed; you end it by hand or it goes at the next restart of the machine. (b) **A looser replacement**: each time a command starts, workriver reads which processes are under Codex at that moment and remembers their sessions. Cost: a read of the process table at every command, and it remembers "whatever was there about then", not "this command's process" | (a) | Yes |

**No longer to be asked:**

| # | The matter | Why not |
|---|---|---|
| 16 | If the reply to a thread's start or resume gave back the tool shell's environment, the agent's token would be in a kept frame | M4: not found. The token is in neither reply and in no frame of the resumed app-server |
| 15 | A question that does not stop its agent, and that nobody answers | Not a choice of the user's any more: the adapter gives every request for user input as one the harness waits on, by a stated cautious choice, and the history of rule E says what follows if Codex goes on. The asynchronous question is a message (5.5) |
| 20 | Whether to keep decision 161's gate: no confirmation of an answer on a Codex version the cases were not run on | **Withdrawn.** The user removed the gate on 2026-12-06 («去掉»), with what it guarded (the decision of 2026-12-06 on answers): workriver confirms nothing of an answer on any version, so there is nothing to hold back ("The version") |
| 24 | What the user is told where an answer's record is narrower than the option he clicked ("the command ran" for "run and always allow") | **Withdrawn.** By the decision of 2026-12-06 on answers no record says what came of an answer: the card says "answered: <option>", and what the harness did is in the agent's output. Nothing is narrower than anything |

### 14.2 A real Codex with a real subscription, or a scripted stream

| Needs the real subscription (a few turns in all) | The scripted stream stands in |
|---|---|
| The handshake, `model/list`, `account/rateLimits/read` against the account, and whether a rate-limit push comes while idle (N2.0: none in 60 s) | Every approval kind and option, an answer and an interrupt racing, a late resolution |
| One prompt and its echo, one stop mid-turn, one resume after a kill | The join into a running turn; a turn the harness starts |
| One approval a live model really asks for (done in N2.0: asked, declined, the turn finished) | The 429 and its error |
| | Every kill, reconnect and restart case |

Not verified by anything planned: a real subscription running out. **Codex versions
other than 0.174.0**: the use cases run on whatever version is installed and are
compared with that version's list; a version with no list fails the run until the cases
were collected on it and the list reviewed (14.1.3, rule M). No CI runs these cases before
the cutover to main (decision 168; the suite's workflow of 2026-12-09 does not), so until
then that run is made by hand.

**On EC2, later** (the user's budget and rules of 2026-11-30; Codex against a cheap
Bedrock model, no Claude): section 6.2's Linux column and `getsid` on Linux; the lock and
`setsid` there; N2.3's and N2.7's cells on Linux. Nothing is compiled on a 2 GB machine.

### 14.3 Dependencies N2 adds

| Crate | For | Licence, upkeep | Size |
|---|---|---|---|
| `tokio-tungstenite`, without TLS | The sidecar's WebSocket client | MIT; maintained, the usual one for tokio | It is what axum's `ws` feature builds on, so one copy serves both sides |
| axum's `ws` feature | The machine service's `/api/sidecar` | axum is a dependency already | — |
| `rusqlite` in `workriver-sidecar` | `output.sqlite` | Already in the workspace (bundled) | None added |
| `base64` 0.22.1, `sha2` 0.11.1 | A picture that leaves a row's body (4.1) | MIT or Apache-2.0; maintained | None added: the product has both already, `base64` through axum's `ws` |
| `zstd` 0.14.6, without its default features | The frames in `output.sqlite` (4.1) | BSD-3-Clause, and the C library in it too; maintained. `cc` builds it, as it does SQLite | 465 kB |

Turned down for the frames, each tried on the made-up picture's frame of 4.1, which `zstd`
makes 1/2.7 in 1.3 ms: `flate2` 1.2.0, whose window of 32 KiB does not reach the second copy
of the picture (1/1.3 in 76 ms); `ruzstd` 0.9.1, all Rust, whose compressor has the fastest
level only (1/1.3 in 34 ms). For the pictures: `base64` 0.23.1, in the lock through a test's
client alone; `data-encoding` 2.11.1, which comes with `tungstenite` and would do as well.
Process and signal calls stay on `libc`, `libproc` and `procfs`,
which the carried code already uses.

### 14.4 OPEN, for the user

None is left here; 14.1.3 has those of N2.4.

**No longer open**, each written where it belongs:

| Was | The user's decision | Written in |
|---|---|---|
| OPEN 4, running agents at an upgrade that changes the sidecar protocol | U15 ([services.md](services.md) section 1): when the machine service restarts, for any reason, its sidecars restart with it and try to resume all but fresh sessions (5.1); nothing is between versions of a sidecar and its machine service (3.2) | 2.1, 2.5, 3.2 |
| OPEN 1, the time limits | 87: events first, two deadlines | 2.7, 4.4, 6.1, 14.5 |
| OPEN 3, a process that stands in the way | 88: (i) a sidecar that holds its lock and does not answer, `lost` or `starting`, is ended by the user's sweep alone, never by workriver (U15 excepts the sidecars of before a restart of the machine service, which it ends at its start); (ii) a harness that lives on after its sidecar is certainly gone is ended by the machine service itself, that one process, after its pid and start time are checked again | 2.6, 2.7, 6.5 |
| OPEN 6, an agent whose quota is used up | 89, changed by 177: one rule for every error that means the harness cannot be used now; while a message is to do the sidecar asks the harness or tries with that message once a minute; workriver sends no prompt of its own. The manager's reading, told to the user: the message whose turn failed so is to do again | 8.2; [delivery.md](delivery.md) section 5 |
| OPEN 7, the message to a restarted agent | 90: one system message in its place, in two texts | Section 9 |
| OPEN 11, a request that is not an approval | 91: a model's question is a card answered on the page; one marked secret is refused; an MCP server's form is refused for now | 5.5 |
| OPEN 5, `ask` and `auto` for Codex | 92: both as measured; **only `auto` is used** (the user, 2026-12-06); under `auto` a denial is a card with one action, "approve one retry"; a timed-out review is a notice | 5.1, 5.5, 4.5 |
| OPEN 8, processes without a readable marker at a close | 93: the normal exit first; then what is tied by the tree read while the harness lived, or by its session, is ended after pid and start time are checked again; a crash goes by the marker | 6.1, 6.4; runtime.md 5 |
| OPEN 9, what the previous start left, at a recovery | 94: ended before the new start; the restart message says so | Section 9, 6.4 |
| OPEN 10, after the user's force-end | 95: it stays ended, with a start button; a real crash of a manager or a teamlead is still recovered | 6.4 |
| (not an OPEN: the user's requirement) | 98: the file keeps every frame the harness returns whole, in `event.raw`, beside the mapped fields; a read returns it only when asked | 4.1, 4.3, section 7 |
| (not an OPEN: the user's own idea) | 97: a `tool` row keeps the command's process (`pid`, `start`, `sid`); a crash sweep also takes the session of each recorded command process. No listing by working directory; the page says what is left can be ended by hand or by restarting the machine. **Its first two parts set aside by the user's decision of 2026-12-06 («b»)** | 6.1 |
| What a start after a recorded close does with what that close left | 144: before every spawn of an agent, what its earlier starts left is swept; what cannot be ended does not stop the spawn and is told | Section 9, 6.4 |
| OPEN 13, decision 97 when the recorded command's shell is gone at a crash sweep | 145: what has that session is shown as "could not be confirmed as this agent's" and ended by the user by hand; with the shell alive everything in its session is ended. **Set aside by the user's decision of 2026-12-06 («b»)** | — |
| OPEN 12, is anything exempt from decision 98 | 99: what is wanted is the complete output. A streamed delta keeps its mapped text and no `raw`; the completed item's frame, which holds the whole text, is kept whole, like every other frame. An adapter may join deltas into one row | 4.1, 4.3, section 7 |
| (settles the review's first finding on the write-back of decision 92) | 100: the `denied` card goes the one path of every approval, with a time limit; unanswered at the limit it is settled as declined by the sidecar, and nothing is written to the harness. 1 minute in the first version, adjustable in one place. It never holds its agent | 4.5, 5.5, 14.5; inputs.md 2.3 |

Decided here and not asked (the former OPEN 2): a sidecar whose machine service never
comes back waits without limit (2.5). And: a server request of a kind the adapter does
not know is refused at once, as are registered tool calls, token refresh, attestation
and legacy approvals (5.5).

### 14.5 Every time in this file, against "events first" (decision 87)

The values are the first version's and **[two-way]**. None is a question for the user. (The 1 minute of
a `denied` card is the user's own value, decision 100; it is two-way like the others.)

| The time | What the user sees of it | Can an event replace it? | Now |
|---|---|---|---|
| The harness's start, at the sidecar (was `T_up`, 60 s) | A launch that fails | Yes: the harness's exit, or its refusal | **Removed** (2.4) |
| The launch deadline, `T_launch`, 120 s | "Starting" that ends in a failed launch | No: nothing says "it will never come up" | **Kept**, one for the whole launch; recorded at the launch's ask (the sweep before its spawn first asked, B8) and read from that record by every reader (2.7) |
| A message or a stop begun and without its evidence (was `T_confirm`, 60 s) | "Cannot be confirmed" | Yes: its evidence, an error, the turn's end, a death, the user's close (a stop settles no prompt: decision 137) | **Removed**; the page shows how long it has been in progress and that the agent is held at it (4.4) |
| A close's forced end, `T_close` (was 10 s) | A close that reports what it could not end | Partly: a process's exit is an event and ends each wait early; a process that ignores a signal gives none | **Kept and shortened** to 5 s in all (6.1); a sweep's waits and 2.8 are the same |
| A close's first snapshot, 0.5 s from the close (6.1.1) | Earlier normal exit can cost a tree tie still unread | Yes, the snapshot finishing ends the wait early | **Added, the design's own number** (`FIRST_LOOK`): inside the first second, leaving half for normal exit when the read is slow. The machine service's identity read in it is bounded by it too (the manager's decision of 2026-12-13 on the two reviews of the close fix (6.1.1)) |
| A scan's own bound, at each signal of a close (6.1.1) | Nothing, but what one scan reads | Partly: a scan that finishes ends early | **The design's own**: the TERM's scan until a look before KILL is due, the KILL's until a look before the last look; the sends of a scan yield to the next signal's due time (the manager's decision of 2026-12-13 on the two reviews of the close fix (6.1.1)) |
| The read of the machine service's identity, a quarter of what remains of the close (6.0, A2) | A send not made, `unverifiable` | Yes, the read ending | **The design's own**: a read that hangs never holds the close; at the first look, the earlier of it and the look's bound |
| A request called ended 5 s after its turn's end with no `resolved` | An approval card that closes as withdrawn | Yes: `resolved` itself (measured to come after the turn's end) | **Removed** (5.5) |
| **A `denied` card nobody answers, 1 minute** (decision 100) | The card closes as "not approved in time: recorded as declined"; until then it is a pending approval with all that follows (5.5) | No: nothing of Codex ends the offer (measured), and the agent does not wait on it | **Added, as a deadline where no event can come.** The sidecar's timer, counted from the `request` row's time; one constant of the Codex adapter |
| The sidecar's exit after its harness died (was 5 s) | An agent that becomes `stopped` | Yes: its report being written | **Replaced**; the forced end bounds it (2.8) |
| Observing an unbound agent again (was 1 s doubling to 60 s) | How soon a `lost` agent whose sidecar died becomes `stopped` | Yes: the child's exit, or the instance lock coming free | **Replaced** by the event (2.6). A short repeat (250 ms to 5 s) is kept only while a harness that is not ours outlives its sidecar: an event exists for that on each system and can replace it later. The first observation at least 1 s after first sighting may send TERM. The first at least 5 s after TERM may send KILL (6.5) |
| A free lock and a `harness.json` with only this start, younger than 5 s | A lost or starting agent can be declared dead | No process was recorded to watch | Observe again when the file reaches 5 s, the forced end of a close (2.6) |
| Nothing received for 45 s | `lost` on an agent whose sidecar hangs; "its sidecar does not answer" | Not in the one case it is for: a process that hangs with its socket open. A connection that closes is an event already | **Kept** (3.1) |
| The sidecar's look at its file, once a minute (decision 177) | When an agent whose harness could not be used goes on with a message that is to do | Partly: a message that arrives is an event, and is asked or tried at once | **Kept**, one interval for every reason (8.2) |
| Idle reminders, 10 and 30 minutes | The reminder messages | They are periods of nothing happening: a time is what they are | runtime.md section 6, the user's; not changed here |
| The first frame within 10 s; ping every 15 s; reconnect 250 ms to 5 s; a refused sidecar trying again every 60 s; the consumer's pause after a panic | Nothing, but a delay | — | Internal, **[two-way]** |
| The login shell's PATH within 5 s; the model list within 10 s | A machine service that starts with its own PATH; an empty model list | No: a program that hangs gives no event | **Kept** (2.1, 5.8) |
| The output's `head` at most every 200 ms (one for the background comes beside it, 3.3); output rows committed every 100 ms | How live the output is | They are rates, not limits | Kept (perf.md item 14) |
