# next, revision 3.5: N2 in detail — the sidecar, its protocol, the Codex adapter

The main document is [README.md](README.md). This file makes fixed what
[runtime.md](runtime.md) leaves to N2 as direction or as "N2 sets it". It changes no
decision of the user and nothing of the N1 side of the seam: the `Runtime` trait and the
notice table of runtime.md section 12 stand as they are, and what this file adds to them is
additive (a field, a notice kind, a method) and is listed in section 12 here.

**Revision 3.5 is not additive in one place.** The user's decisions 102 to 115 put
everything that waits for an agent into the daemon's database and take the queue out of
the sidecar ([delivery.md](delivery.md)). Slice N2.1 was built and merged before that.
**Section 15 says exactly what of the merged version-1 protocol and file stays, what is
added, what is unused and what changes**; nothing has shipped, so each change is allowed,
and each is listed there.

**Status.** FIXED for N2's build, once reviewed. Where it and a *direction* section of
runtime.md (1, 2, 3, 5, 6, 7, 8) differ, this file holds, and section 13 lists each
difference. Marks: **[one-way]** a door (section 11 collects them); **[two-way]** a name or
a constant; **OPEN n** a choice the user sees, not decided here. One is left (14.4):
OPEN 4, which is not to be decided now; 14.1.3 has those of N2.4: OPEN 14 to 19 (four settled by the user: 14 by decision 163, 17 by 162, 18 by 164, 19 by 161, which he lifted again with decision 169; 15 and 16 fell away with what the use cases showed) and **four asked by the revision made after the measuring, OPEN 21, 22, 23 and 25** (20 and 24 were withdrawn with decision 169: workriver does not verify what the harness did with an answer). The others are the user's decisions 87 to 100
and are written where they belong.

**Time** (the user's decision 87; the question was «一定要按时间来定吗？»). **Events first: wait
for an event wherever one can come, and keep a deadline only where none ever can.** There
are two deadlines: one launch deadline, which covers the launch up to the harness being
up, and a short forced end at a close. A prompt written and not confirmed has none.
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
  subgraph daemon[Daemon]
    rows[(rows: deliveries, claim)] --> dispatch[dispatch: owed, more, ask]
    q[one queue] --> consumer[one consumer] --> rows
    pos[(local: applied position per stream)] --- consumer
  end
  subgraph sc[Sidecar, one per generation]
    given[what it was given: at most one message] --> core[core: record, turns, state]
    core --> adapter[adapter: Codex]
    core --> file[(output.sqlite: event, action)]
  end
  dispatch -- "owed, more, ask, events {after}" --> given
  core -- "hello, take, then notices in seq order" --> q
  adapter -- "stdin / stdout" --> harness[codex app-server]
  harness --> tools[tool shells, MCP servers]
  daemon -. "reads output.sqlite read-only" .-> file
```

1. **One sidecar process per generation, and never a second.** The harness is on the
   sidecar's pipes and dies with it (measured: gone within 50 ms of the sidecar's SIGKILL),
   so there is nothing for a restarted sidecar to come back to. A sidecar that dies is a
   dead generation; recovery is a new generation that resumes the session. **[one-way]**
2. The sidecar connects to its daemon over a WebSocket and keeps reconnecting for as long
   as it lives. What it reports is first a row of its own file and then a notice, sent in
   the file's order; the daemon tells it where to go on from, so nothing is lost and
   nothing applied twice.
3. The action record and the output are one SQLite file per agent, written by the sidecar
   and read by the daemon directly, read-only. The protocol has no read messages.
4. **The sidecar holds no queue and no state of a delivery.** What waits for its agent is
   in the daemon's database. The sidecar asks for one delivery at a time and says its
   situation (`take`); the daemon records `handed` and gives one (`ask`). The sidecar's
   file holds evidence of what it did and saw ([delivery.md](delivery.md); section 4.4).
5. `dead` is one local observation: the instance lock is free and the recorded harness
   process is gone. A connection that is lost, late or silent never gives it.

## 2. The process

### 2.1 The daemon's own start

- The data directory is the owner's alone. The daemon makes it with mode 700 if it is not
  there. One that is there is used only when it is a directory (not a link), owned by the
  daemon's effective user, with no group or other permission bit; anything else is refused
  before its lock or its store is opened, and the refusal says how to fix it (`chmod 700`).
  **That is all that is checked**: what is in the directory (the store's files among it) is
  not refused for its own mode, since the directory keeps every other account out of it;
  and the daemon sets no file mode creation mask of its own, which the sidecar and the
  harness would inherit and apply to the files the harness makes in the user's project.
  **An access control list is not read**: one the user put on their own tree is the user's
  configuration, and what this promises is about the directory's owner and mode.
- The daemon takes `<data>/lock` (an exclusive, non-blocking file lock, `File::try_lock`
  of the standard library) before it opens the store, and holds it while it runs. A second
  daemon on that directory says so and exits. **It is opened by one function**, the
  daemon's and that of whatever takes the directory before it starts (the development
  build's `claim`): never through a link, never with a wait (a FIFO there is refused, not
  waited on), only a regular file; so a lock path that is anything else is refused before
  anything of the directory is written.
- Its listener is bound right after the store is opened, before anything that could act
  starts: a daemon that cannot have its port stops there (14.1.1's order).
- It reads the user's login shell's PATH once: it runs the login shell (`$SHELL -l -c`)
  with a command that prints the PATH between two marker lines, and takes what is between
  them only when both markers came, within 64 KiB, and the shell exited with success, all
  within 5 s for the whole read (a process the shell left behind that holds the output open
  is not waited for). On any failure it keeps its own PATH and logs it.
- **The daemon is a named identity, and hands no one's marker on** (6.0, rule A item 2).
  Once it holds `<data>/lock` it writes its pid, start time and boot into that file
  (truncated and written whole; the lock's holder is its only writer), before its
  listener is bound and before anything of it can act. Whatever builds a set of
  processes to end reads it there and drops that process and what stands under it: a
  daemon that an agent was asked to start from its shell is under that agent's harness,
  in its session perhaps, and may carry its second marker, and no tie may take it.
  **A stated limit**: between its start and that write, a few file operations, it is not
  yet named. Its entry removes every `WORKRIVER_*` from its own environment before it
  starts a thread or a process (page.md 21.2 rule 2), so what it starts inherits none.
  That does not change what the system shows of the daemon's own environment, and no
  environment is evidence against a process (6.0, A2): the daemon is left out by its name
  alone.
- Its runtime is made with a sender into the one queue: a child's exit and a sweep's
  completion come back through it (the trait needs no method for this).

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
   write `launch.json` there (to a temporary name made new, exclusively, whatever was left
   under it removed first; then renamed), with no secret in it. **This write is the
   count of the agent's starts** (6.0, B5). **Then**, in this order and before the
   sidecar is made, the launch's record in `machine.sqlite` is marked `may_have_run`;
   no child is made unless both writes succeeded. So a mark always has a `launch.json`
   beside it, and the mark says "a sidecar of this generation may have run", never that
   one did: only its absence proves that none ran:

   | Field | |
   |---|---|
   | `protocol` | The protocol version this daemon speaks (section 3.2) |
   | `agent`, `generation`, `role`, `name` | From the row |
   | `harness`, `harness_path` | The harness and the executable of `machine_harness.path` |
   | `model?`, `dir`, `approvals`, `resume?` | What it is started with; `resume` is `agent.session` |
   | `daemon` | `ws://127.0.0.1:<port>/api/sidecar` |
   | `home`, `port` | The data directory and the local API's port, for the agent's command line. **The port is not changed while an agent runs**: it is in this file and in the harness's environment, and neither is read again. A daemon that starts on another port finds each such agent `lost` with its lock held and that agent's own commands failing; the machine page says, for each, "started for port N; this daemon listens on M" (read from this file), and the ways out are the daemon on port N again, or the agent's end |
   | `path` | The login shell's PATH of 2.1 |
   | `marker` | `<agent id>/<generation>/<tag>` (section 6.2) |
3. Start `workriver host --dir <that directory>`: the daemon's own executable, in a session
   of its own (`setsid`), standard input from `/dev/null`, output and errors appended to
   `sidecar.log` there (moved to `sidecar.log.1` first when over 10 MiB; a link under that
   name is removed and the log made new). **It inherits its standard streams and the
   locked descriptor** (named to it by `--lock-fd`). The descriptor is marked to close at an exec
   from the moment it is opened, and that mark is cleared in this one child only, after
   its fork and after the marking of every other descriptor below; so any other process
   the daemon starts holds a copy only from its fork to its exec. The daemon closes its
   own copy once the child is made, **without unlocking** (an unlock through any copy
   would free the lock for all): from the fork on the child holds the lock, whatever
   becomes of the daemon. Between its fork and its exec the child holds a copy of every
   descriptor the daemon had, the daemon's own `<data>/lock` (2.1) among them, so a daemon
   started on that directory in that interval is refused until the exec: 2.1's rule doing
   its work, not a defect; the interval is the fork-to-exec of this spawn, and nothing is
   claimed or replaced in it (N1). Every
   other descriptor of the daemon, found by listing what the daemon holds open (not by its
   descriptor limit, which may have been lowered below one it holds), is marked to close
   at its exec; a list that cannot be read whole, or a descriptor that cannot be marked,
   fails the spawn (and the sidecar does the same for the harness, 2.4). Its environment is the daemon's, plus:

   | Variable | |
   |---|---|
   | `WORKRIVER_SIDECAR_TOKEN` | The sidecar's token (runtime.md 4.1) |
   | `WORKRIVER_AGENT_TOKEN` | The agent's token, for the sidecar to hand on |
   | `WORKRIVER_AGENT` | The marker. The sidecar carries it too, so the process list finds it |

   The names of the first two are **[two-way]**: daemon and sidecar are one binary at a
   spawn.
4. Keep the child's handle. Its exit is an event. The thread that sees the exit is started
   before the child, and no child is started if it cannot be; a daemon whose process lets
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
generation: while the sweep is put aside for the lock, across a `Swept` sent and not yet
handled, a `Swept` that failed (its record not written included), and a consumer that
started again. **That launch state is one value per generation and only moves forward**:
nothing, pending (asked), then spawned (the spawn made or failed) or off (`kill`), never
back. The three calls that are its transitions set it, and nothing else does: the ask of
the sweep before the spawn, for the generation its id names, before its record is
touched, and before anything of the ask can return (an ask of an id already running
included); `spawn`; `kill`. A call that finds a later value changes nothing, so their order
does not matter: an ask after a `kill` or a spawn is answered and starts nothing. No record
sets it, and no read: after a restart the runtime keeps none, and the look reads the lock.

`spawn` fails with `HarnessMissing` when `harness_path` is not an executable file, and with
`Failed` when the directory, the file or the process cannot be made.

### 2.3 What the sidecar does first

0. **Keeps its children waitable before it starts anything**, as the daemon checks for
   itself (2.2, step 4): a SIGCHLD it was started with ignored is set back to its default,
   `SA_NOCLDWAIT` is cleared, and the action is read again. One that cannot be read, set,
   or does not hold after: it logs and exits with 78 before it takes anything, since a
   harness the system reaped by itself could have its number taken before a signal
   (6.0, A3).
1. **Locks the descriptor it was given** (`--lock-fd`), exclusive and without a wait,
   **before anything else**: the same open file the daemon locked, so the call succeeds
   and shows that it holds the lock. It uses that descriptor only if it is `<dir>/lock`
   (the same device and file as that name) and never opens the name in its place; it
   marks it to close at an exec again, before it starts anything. Started by hand with
   no descriptor, it opens that file and makes the same call. Not taken, or not that
   file: it logs and exits with a status of its own (75): at most one sidecar and one
   harness of an agent. It tries once.
2. Reads `launch.json`, then **writes who it is into the lock's file**: its pid, start
   time, boot and generation (truncated and written whole; the lock's holder is its
   only writer), as the daemon does with its own lock (2.1), and **into exactly one
   file**: the descriptor it locked is a regular file with one name (one link), that name
   is `<dir>/lock` itself and no link, before the write and after it. Otherwise nothing is
   cut or written; a name replaced while it was written is an error, never a write.
   **Assumed, and stated**: a live lock's name is never replaced (a data directory is
   restored only with its daemon and its sidecars stopped). This is the one record by
   which anything else may call a process "the sidecar of this agent" (6.0, rule A item
   1; 6.4). **Whole or not at all**: when it cannot be written (its start or the boot
   cannot be read, or the write fails) the sidecar logs it and exits with 78 before it
   connects or starts anything, since a sidecar that cannot be named could not be
   identified by 6.4 and would hold the lock with no one able to end it as the sidecar;
   its exit frees the lock and the launch fails by the ordinary path. There is no
   "running unnamed" state. Then it opens `output.sqlite` (section 4.1) and removes the two token
   variables from its own environment after reading them.
3. Connects, says `hello` with no state (the harness is not up), and waits for `owed`.
   **It starts no harness before it has read its first `owed`.** A close in it: no harness
   is started, the close is carried out on nothing (section 6.1) and `closed` reported.
4. Otherwise starts the harness (2.4), and on the adapter's "up" reports the first `state`
   with the session, the model and the version (X11 completes the launch on it).

The sidecar finds the daemon by `launch.json`'s `daemon`, at every connection.

### 2.4 The harness process

- Started by the adapter's command line (section 5.1) in `dir`, **as the leader of a new
  session and process group** (`setsid`), with pipes for its input, output and errors and
  no other descriptor of the sidecar's (found and marked as 2.2 does it). Its
  errors go into the output as `notice` events.
- Its environment is the sidecar's own (the daemon's), changed so:

  | | |
  |---|---|
  | `PATH` | The directory of the sidecar's own executable, then `path` of `launch.json`: `workriver` in the agent's shell is the daemon's own version (measured: a tool found our command only when its directory was on the inherited PATH) |
  | `WORKRIVER_TOKEN` | The agent's token |
  | `WORKRIVER_AGENT` | The marker |
  | `WORKRIVER_HOME`, `WORKRIVER_PORT` | For the command line; names as `cli` reads them. With `WORKRIVER_TOKEN` **[one-way]**: after an upgrade the command line on this PATH is the new one, and it reads these names in the shell of an agent started before |
  | Removed | `WORKRIVER_USER`, `WORKRIVER_SIDECAR_TOKEN`, `WORKRIVER_AGENT_TOKEN`, and what the adapter lists as the harness's own per-session variables (a daemon started from inside an agent's shell must not pass that agent's on) |
- **Before** it starts the harness the sidecar writes `harness.json` (temporary name,
  renamed) with `generation` alone: "a harness of this generation is being started". Right
  after the start it writes it again with `generation`, `pid`, `start` (the process's
  start time; left out when it could not be read, never written as 0), `pgid`, `sid`,
  and `boot`: the system's name for this run of the machine (6.0, rule A item 3: Linux
  `/proc/sys/kernel/random/boot_id`, macOS `kern.bootsessionuuid`; a text, compared
  whole), **[one-way]** as the other names are. A boot that cannot be read is left out,
  and such a file is not whole (2.6). The `launch` row has `boot` too,
  for what that generation's rows record (4.3). **An identity read from a file is
  compared only under its boot** (6.0, A3). It is what `observe` reads (2.6).
- **The sidecar sets no time limit on the harness's start.** What ends a start that fails
  is an event: the harness's exit, or the adapter's `Failed` (an error reply to the
  handshake or to the thread's start). Then the sidecar ends what is left as a close does
  (6.1), reports `state stopped` with the reason, and exits (2.8). A harness that neither
  comes up nor exits is ended by the one launch deadline, the daemon's (2.7).
- **A start whose setting up fails once the harness's process exists** (`harness.json`
  naming it, its input, the threads that read its output and wait for its exit) **is ended
  as every end is**: what its launch ties, taken while the leader is held, gets TERM, then
  KILL 2 s after to what is left, one process a signal, all within the forced end of a
  close (6.1), its clock running from before the snapshot. The leader is reaped only once
  its exit is seen; one that has not exited by the forced end is reported `alive`, nothing
  more is sent to it, and it is waited for by a thread of its own.

### 2.5 When the daemon is gone, and when it comes back

- The sidecar goes on: the harness runs, the turn continues, every event is written to the
  file. The agent's own commands fail meanwhile; that is the agent's to see.
- It connects again after 250 ms, doubling to 5 s, with jitter, **without limit**: a
  sidecar whose daemon never comes back waits, and its agent with it. This follows from
  "a daemon restart stops no agent" (an upgrade takes as long as it takes) and is decided
  here, not asked. Each connection begins with `hello`.
- **The connection is refused for good** (HTTP 401 at the upgrade: the token is ended or
  unknown; or `refused`, 3.2):
  - A sidecar that has started no harness exits at once. It holds nothing.
  - One whose token is ended and whose harness runs is a process of a generation the row
    has left (runtime.md 12.4): it stays, tries again every 60 s, is in the process list
    under its marker, and is ended by the user's sweep (6.4). No reaction signals it.
  - For `refused`: section 3.2.
- **A signal to the sidecar** (TERM, INT, HUP: a sweep, or a hand) is a close by hand: it
  carries out section 6.1 and reports `closed`. With no close arrived S7 records it as
  runtime.md 12.3 says (closed by workriver: there is no close row, and nothing else says
  who closed). This confirms S7's treatment; nothing
  is added to it. A KILL is the sidecar's death (section 2.6). What the user's sweep of an
  agent that does not answer leaves, whichever of the two happens, is 6.4 (the user's
  decision 95).

### 2.6 `dead`, and the way to it when a sidecar hangs with its lock

`Runtime::observe(agent, generation)`, two system calls and one small file, never a wait:

| Sees | Answers |
|---|---|
| The sweep before that generation's spawn was asked of this runtime, and neither the spawn was made nor the launch failed (2.2) | `NotStarted`, without looking: nothing of it runs, and it is not dead. The consumer leaves the row as it is, claims nothing over it, and asks for the sweep before its spawn (section 9) |
| The instance lock cannot be taken (it tries; if it got it, it holds it across the look and releases it after). A sidecar holds it, from before its `launch.json` was written (6.0, B1); or an execution of this runtime does, and the look comes again at its end. The look also says whether the lock's file names a live sidecar of the generation `launch.json` names, for the page and for 6.4: "held, by nothing identified" is shown as that | `NotKnown` |
| The lock is free, and `harness.json` is absent, names another generation, or names a process (`pid`, `start`, under `boot`) that is not running (another boot; no process of this account with that pid and start; or one that has exited and is not reaped) | `Dead` |
| The directory, `harness.json` or the process cannot be read or looked at; the file makes no sense, or is not a regular file of at most 64 KiB (it is opened without a wait and without following a link); or it names a process but not whole: an identity is `pid`, `start`, `pgid`, `sid` and `boot` all there, and the boot of this run could be read to compare, and a `start` of 0 (what an older sidecar wrote when it could not read one) is no start | `NotKnown`, the reason logged; looked at again as a running harness is. **`Dead` only on evidence** |
| The lock is free and `harness.json` names this generation alone, as the record made before the harness's start has it (no `pid`, `start`, `pgid` or `sid`: the sidecar died while it started the harness) | `NotKnown` while that file is younger than the forced end of a close (6.1): the harness, if it was started, loses its pipes and goes. **After that, `Dead` only on evidence, as everywhere**: the harness carries this generation's marker (2.4), so the look reads the table, and with no process that shows that exact marker it is `Dead`. With one, or with a table that cannot be read, it stays `NotKnown`: the page says "its sidecar died while it started the harness; these processes of it still run", they are in the list (6.3), and the user's force-end is the way out (6.4; the lock is free). **A stated limit, with its bound**: both must hold: the sidecar died between the return of the harness's start and the write of its identity, which is the next statement after that start; and that harness's own environment cannot be read. Then no marker shows it and this answers `Dead` beside a harness that lives. No adapter starts such a program, and each adapter's contract test asserts that its harness's marker is read. Nothing more is built for it in this slice |
| The lock is free and that process still runs | `NotKnown`; observed again |
| The directory is missing | `Dead`: nothing was ever spawned for that agent here (the claim was committed and the daemon stopped before the spawn) |

**When an unbound agent is observed again: on an event, not on a clock.** For as long as
an agent's close is not accounted for and it has no binding:

- A sidecar that is this daemon's child: its exit is the event (2.2).
- A sidecar that is not (the daemon restarted): the runtime keeps one thread per such
  generation blocked in a wait for the instance lock. The wait returns when the holder is
  gone; the thread lets the lock go at once (it never uses it, never hands it on: 6.0,
  B6), wakes the executions put aside for it, and sends "the lock is free" for that agent
  and generation through the one queue, as a child's exit is sent; the consumer observes.
  It is the one waiter of that agent's lock in the daemon, started by whatever found the
  lock held and needs it.
  The thread ends there. So a `lost` agent whose sidecar dies later becomes `stopped` by
  itself, when it dies. A thread that cannot be started leaves no mark that one waits, and
  the repeated look below takes its place.
- The lock is free and the recorded harness process still runs: no event comes from a
  process that is not ours, on every system, without code of each system's own; the
  runtime tells the consumer to look again after 250 ms, doubling to 5 s (**[two-way]**; an exit event of
  the system, `kqueue` or a pid file descriptor, can replace this later). The doubling
  starts again from 250 ms when the generation binds, or when a look answers anything but
  "the recorded harness runs". A look that could not read or identify what it looked at
  arranges its own retry, 250 ms doubling to 5 s while such looks follow one another; the
  two pauses do not carry over into each other. A harness lives
  a moment longer than its pipes, so this ends by itself in all but the second case below,
  **and there the daemon ends that one process itself** (the user's decision 88; 6.5):
  each of these observations is where it checks and signals.
- The lock is free and this generation's `harness.json` has no process yet: the runtime
  tells the consumer to look again when the file reaches the age of a close's forced end
  (5 s), and then as for a recorded harness that still runs, while the table shows a
  process of that generation's marker.

**Whatever answered `NotKnown` owes the next look.** Only the runtime knows which of the
four it saw, so each time it answers `NotKnown` it has arranged the event that brings the
next observation (the child's exit, the lock's thread, a timer it asks of the queue), and
sends it into the one queue. Its timers are the queue's, so no thread of its own is needed
for them, and a consumer's restart does not drop them. The consumer keeps no timer for an agent the machine does not show dead;
its own timer is for a step of its own that did not complete (section 12).

**Two cases where a close cannot be immediate**, and what the user sees in each:

1. **A sidecar that hangs while it holds its lock** gives `NotKnown` for ever: the row is
   `lost` (or `starting`), a close stays as it is, waiting or handed. The page shows on the agent "its sidecar
   does not answer", with its processes (6.3). **The way to `dead`
   is the user's sweep** (6.4) of those processes: the sidecar among them gets TERM, then
   KILL; the kernel frees its lock; the lock's event brings the next observation, `Dead`,
   and what was handed goes on by runtime.md 12.2 (a close: the marker sweep, then
   `closed`). **Nothing in the daemon ends such a process by itself, after any time**
   (the user's decision 88, the former OPEN 3): what such a sidecar is doing is not
   known, and ending it is the user's.
2. **The sidecar is gone (its lock is free) and the harness it recorded does not exit**
   (hung, or stuck in its own exit; measured for Codex: gone within 50 ms; not measured
   for a harness in the middle of a turn). The row is `lost` and `NotKnown` for as long
   as that process lives. Nothing here is unknown: the sidecar is certainly gone, and the
   process is the one our own sidecar recorded (`pid`, `start`). **The daemon ends that
   one process itself, after checking its pid and start time again** (decision 88; 6.5):
   it is what the sidecar would have ended. The next observation answers `Dead` and what
   was owed goes on as in case 1. The page shows "its sidecar is gone; its harness
   process is still running" while observations still find that process. The grace periods
   and the next observation determine how long the line stays visible (6.5). If the signal could
   not be sent or did not end it, the user's force-end is the way out, and here it needs
   no sidecar to act: the lock is free, so the daemon is the hand (6.4). Where the system
   lets nothing be signalled safely, the page names the pid to end by hand, and the next
   look answers `Dead` once it is gone.

The page shows case 1's line when the row has had no binding for 45 s while its lock is
held (the silence bound of 3.1, the one time no event can replace), and case 2's while
the process is observed. In both cases it offers "end its processes" only beside a
close that cannot complete (6.4).

### 2.7 A launch always ends

A row cannot stay `starting` for ever. **A close asked while it is `starting` waits as a
delivery** (the user's decision 86, which replaces decision 80: no refusal, and
the page does not disable Close). Its row is all that says it arrived, from its arrival. When the sidecar
says `hello` the close is handed in the binding's unit and is first in its `owed`, and it
closes at once: no harness is started if none was, and no prompt is written (2.3). There is no way to call a start
back. If the sidecar never connects, the launch deadline below fails the launch, the
generation is known dead, and the daemon carries the close out as any close of a dead generation
(runtime.md 12.2: the marker sweep, then `closed`).

| The launch | Ends by |
|---|---|
| `spawn` fails | X11 fails it at once (runtime.md 12.1 item 5) |
| The child exits before "up" | Its exit is kept; the launch fails when `observe` says `Dead` (12.1 item 5) |
| The harness exits, or refuses its handshake or its thread, before "up" | The sidecar reports `state stopped` with the reason (2.4); X11 fails it |
| **The row is still `starting` at the launch deadline** (the sidecar never said `hello`; or it said it and no "up" came: the harness neither came up nor exited; or the sidecar went silent) | **`T_launch` after the launch's ask (the sweep before its spawn first asked: below, and B8), one deadline for the whole launch up to the harness being up** (120 s in the first version; decision 87; it covers the sweep every spawn waits for, section 9): **the consumer has the runtime kill the sidecar child it holds for that generation** (`Runtime::kill`, section 12: KILL through the child's handle, so the process is certain; a runtime that holds no such child does nothing). **A kill that cannot be done now** (the runtime holds the child but cannot show that it is still its own, or the signal failed: 2.2) sends nothing, and the deadline stays owed until the row is settled: it comes again after the pause of an unsettled step, and the row's state and generation are read again then. An uncertain signal is never sent. The exit follows the second row. **With no spawn made yet** (the runtime says `NotStarted`: the sweep before it has not reported, is put aside for the lock, or failed and is asked again) the launch fails as a failed `spawn` does, first row: nothing was spawned; the runtime is told (`kill`), lets the lock go if it keeps it, and answers `NotStarted` no longer; that sweep's worker, if it still runs, finds another fence at the next start (6.0, B5), and its `Swept`, if it still comes, starts nothing (section 9). If that sidecar had started a harness, the harness loses its pipes; one that still does not go is ended by the daemon (6.5), and what else outlives it is a leftover (6.3). A start has no event that says "it will never come up", so this deadline stays |
| After a daemon restart: `starting`, no child of this daemon, `Dead` | Carry out a close that waits or was handed, by the marker sweep. With none, claim a new generation (runtime.md 12.2) |
| After a daemon restart, or after the consumer started again from a panic: a row found `starting`, `NotKnown` | **The deadline is the recorded one** (below), not a new one. Its `hello` binds if it lives, and its "up" completes the launch for as long as the launch has not been failed, before the deadline or after it: the deadline gives the right to end a launch, it ends none by itself. At the deadline, or found past it, still `starting`: if the runtime still holds the child (a panic keeps the runtime and its handles), the consumer kills it as above. If it holds none (a restart), nothing of the daemon ends it (decision 88: a sidecar that holds its lock is ended only by the user's sweep): the page shows "starting: it did not come up" with its processes. Only beside a close does the page offer "end its processes" (6.4). Once the sweep leaves the generation dead, the close takes effect and the agent stays closed |

**The deadline is a time kept with the launch, and the timer only brings the consumer to
it** (6.0, B8). **Its origin is the machine's**: when the sweep before a spawn is first
asked, in the pass that follows the claim's commit, the runtime
writes the deadline into that action's record in `machine.sqlite`: the boot, and
`T_launch` ahead on the boot's own clock, the one that goes on while the machine sleeps
and that no setting of the calendar moves (Linux `CLOCK_BOOTTIME`, macOS
`CLOCK_MONOTONIC`). Asked again, the record keeps the time it has. So it is one time for
every reader: the consumer that started again, the daemon that started again (under
another boot nothing of that launch runs any more, and the look says `Dead`). **It is
read where the effect is made**: `spawn`, holding the lock, refuses a launch that is past
it, read at its last step (after `launch.json` and the launch's mark, just before the
child), so nothing that delays the consumer between a `Swept` and the spawn, or the spawn
itself, can start a launch late. A launch refused there has its `launch.json` and its mark:
it is one that may have run, and the next start's sweep treats it so (6.0, B5). The consumer asks the runtime for the time (`Runtime::deadline`) wherever it
arms its timer; it keeps none of its own. **The row's `state_since` is what the page
shows, never this clock**: what passes between the claim's commit and that first ask is
the consumer's own delay and is not counted. **Only the launch's ask makes its record**:
the read of the time only reads, and the consumer reads it after the ask. **A row found
`starting` with no such record** (the file was lost, its sidecar living or not) **keeps no
time and arms no timer**: nothing of the daemon acts at that deadline (it holds no child
of it: the last row of the table), and no spawn of that generation comes without an ask,
which makes a record. The page's "starting: it did not come up" then shows at once for
such a row, not `T_launch` after the restart. The record is not made up either: an
unmarked launch record says the generation never ran, so the sweep before the next
generation would look for nothing of one that did run. **The
timer is a prompt, not the deadline**: it is armed for what is left by the recorded
clock, and when it fires the time is read again and, if it is not yet due, armed again.
The queue's own clock may stand still while the machine sleeps, so after a sleep the
launch can be failed late, by at most what was left of `T_launch`; nothing is started
late, since `spawn` reads the recorded clock itself.

The launch deadline is one timer per generation, kept by the shell around the consumer
(runtime.md 12.1 item 4) and asked for by the consumer **when it first meets the row
`starting` at that generation in its life with a time read**: after the launch's ask, at
the claim, or at the consumer's start for a row found `starting`; its time is the recorded
one. A read that fails is made again after the pause; one that finds no time arms nothing,
and the row is met again at its next step. `T_launch` is a constant of the daemon. The sidecar has no deadline of its own for the start (2.4).

### 2.8 When the harness dies and the sidecar lives

1. The sidecar sees the exit while it holds the leader unreaped (`waitid` with `WNOWAIT`),
   ends the members of the harness's group (TERM, then KILL, in the forced end of 6.1),
   **each by a signal of its own and none that rule A's item 2 drops** (6.0),
   so that what is in that group goes with it, then reaps. It runs no marker sweep: no close was
   asked, and what a tool shell detached is a leftover for the user (6.3). Measured in
   N2.0 for Codex: the group holds the harness alone. An stdio MCP server leads a group
   of its own; it loses its pipes with the harness, and one that stays is a leftover,
   listed when the start gave it the marker (6.2).
2. It gives everything it was given and has not finished its outcome, in its file first
   (runtime.md 12.3): a message or an answer not yet written "not written (harness
   gone)"; a prompt written and not confirmed "in doubt, gone"; an answer marked and
   without outcome "in doubt, gone"; a stop whose interrupt was written and not answered "in
   doubt, gone". Then the span that was open ends `unknown`: a stop taken for it (its
   interrupt answered) ends `unknown` by that
   end ([delivery.md](delivery.md) 5.1, row 23). A stop read after this is "not written:
   harness gone" (4.4). With a close given it reports `closed` instead of step 3.
3. It writes and reports `state stopped` with the reason.
4. **It exits when step 3 is written**, and no later than the forced end of 6.1 after
   step 1: everything is in its file, which the daemon reads for a generation known dead.
   The lock is free when the process is gone. One wait inside that forced end, as built
   in N2.1: a sidecar that is connected and has not yet been sent `events` (3.5) waits
   for it before it exits, so that the `stopped` or `closed` of this moment is sent and
   not only written (a close in the first `owed` of 2.3 is the case). Not connected: it
   does not wait.

## 3. The connection

### 3.1 Transport and bounds

`GET /api/sidecar`, upgraded to a WebSocket, on the daemon's local listener, with
`Authorization: Bearer <sidecar token>`. The entry turns the token into
`sidecar(agent, generation)` before the upgrade; an ended or unknown token, or one that is
not a sidecar's, gets 401 and no upgrade. A read that fails (the store) is not a refusal:
503, no upgrade, and the sidecar tries again as after a connection that failed. **The address, the listener and this way of authenticating are [one-way]**: a
sidecar of an earlier version connects again with them after its daemon's upgrade.
Every frame is one JSON-RPC 2.0 notification in a text frame
(`{"jsonrpc":"2.0","method":…,"params":…}`): **no frame has an id and none is answered.**
What a side does with something it does not know is 3.2.

| Bound | Value **[two-way]** | Its expiry means |
|---|---|---|
| One frame | 64 MiB | The connection is closed. A lost connection |
| The daemon's end of a connection | in order | A refusal or other frame published before a `hang_up` is written, then the close. At the `hang_up` the reader stops at once (nothing of that connection is read, authenticated or queued after it: a frame's authentication, which reads the store, runs apart from the reader, and what it gives after the end is dropped), and the writer is given 2 s **from that moment**, counted by the writer itself whatever the reader is doing, then cut. A connection dropped for a full buffer is cut at once. A reader waiting for room in the queue does not hold its end up. Each connection's end is told once (`Disconnected`), whatever ended it, a panic in its handling among it: a guard made when the connection's line is made takes the line away, cuts the writer and tells the end when it goes |
| The first frame after the upgrade must be `hello` | 10 s | The connection is closed. Nothing was bound, nothing changes |
| Ping, by both sides | Every 15 s | — |
| Nothing received (no frame, no pong) | 45 s | The side closes the connection. For the daemon this is `Disconnected`: it observes, and the answer is `NotKnown` or `Dead` by section 2.6. **Never `dead` from the connection.** A connection that closes is an event and needs no bound: both ends are on one computer, and a process that dies closes its socket. This bound is for the one case that gives no event, a process that hangs with its socket open |
| The daemon's buffer of frames to one sidecar | 256 frames; the first `owed` of a binding is always admitted | The connection is dropped (runtime.md 12.1 item 2) |
| A connection's share of the daemon's queue | 64 notices | Its reader waits; the sidecar's sends slow down. Nothing is dropped |
| The sidecar's reconnect | 250 ms doubling to 5 s | — |
| The consumer's pause after a panic | 1 s doubling to 60 s | — |

In the terms of liveness's three answers (runtime.md 12.2): `alive` is a binding;
every expiry above ends at most a binding; `dead` comes only from section 2.6.

### 3.2 The protocol's version

`hello.protocol` is an integer, **1** in N2. **[one-way]**: a sidecar outlives its daemon's
upgrade, so a daemon meets sidecars of earlier versions.

- A new field, a new method, a new kind of request and a new value of an enumeration do
  not change the version. The version changes only when the meaning of something existing
  changes.
- **What each side does with what it does not know** is part of version 1 **[one-way]**,
  because the side that does not know is the older binary and cannot be changed later:

  | It reads | The sidecar | The daemon |
  |---|---|---|
  | A field it does not know | Ignores it | Ignores it |
  | A method it does not know | Ignores it and logs | With a `seq`: **moves the position past it** (3.5), changes nothing else, logs. Without one: ignores it and logs |
  | A request (`owed`, `ask`) whose `what` it does not know, has none, or a known one whose content it cannot read | Its identity (`action`, `generation`) is read apart from its `what`, so a request it can name always gets its outcome. The daemon hands a sidecar only what its `hello` stated (`carries`, 3.3), so this is a defect of one of the two programs. **It records the request and gives it the outcome "not written: cannot read"** (the row `accepted`, the outcome set, the notice sent) and logs it. The delivery waits for a later generation and is never given to this one again ([delivery.md](delivery.md) B4, row 14a). A frame in which it cannot read even the action id: logged, nothing else | — |
  | A value it does not know of `state` or of `how` in a notice it knows | — | Moves the position past the notice, changes nothing, logs |
  | A `kind` it does not know in `pending_added` or in `hello.pending` | — | **Not the row above: `kind` is an open set** (`question` and `denied` are the first two beyond the approvals, 5.5). The request is opened and shown as any other; the page draws what it can of a kind it has no card for (the summary, the options or the form, the request whole) |
  | `refused` with a `then` it does not know, or none | As `close` (below). A `then` that is not a string is one it does not know; a `reason` or a `speaks` it cannot read never makes it ignore the frame | — |

  There is no outcome "not supported" (the user's decision 122): what a sidecar cannot
  carry out is not handed to it. "Not written: cannot read" is not that: it ends nothing,
  and says only that this generation made no attempt.
- **`hello.carries` is part of version 1 from the start [one-way]**: `{"what": [...],
  "answers": [...]}`, the kinds of request (`prompt`, `stop`, `answer`, `close`, as `what`
  is spelled in 3.4) and the shapes of answer (`option`, `form`, 5.5) this binary can
  carry out. The daemon keeps it with the binding and hands only what is in it. A name in
  it the daemon does not know is ignored. A kind or a shape added later is a new name
  here and not a new version. **Anything added later that changes what an attempt does is
  a new name in `carries`, never a field of a `what` already named** [one-way]: a sidecar
  ignores a field it does not know (the table above), and would report the attempt done.
- A daemon lists the versions it speaks. For a `hello` with another, it sends
  `refused {reason: "protocol", speaks: […], then}`, closes, and binds nothing; the row
  is what the observation says (`lost`).
- **What a refused sidecar does next is said by the frame, not built into the sidecar**
  **[one-way]** for the three values and for the default. A version-1 sidecar carries out
  all three:

  | `then` | The sidecar |
  |---|---|
  | `close` (also: absent, or a value it does not know) | Carries out section 6.1 at once and exits, so the generation becomes known dead and is recovered on the new version (a manager and a teamlead by X10; a worker by its teamlead's `agent resume`). A running turn is cut as by a crash |
  | `after_turn` | Goes on without a daemon until nothing is under way (4.5): it takes nothing (it has no daemon to take from), answers nothing, records everything. Then as `close`. If a request that holds (4.5) is open or opens while it waits, it carries out `close` at once. It also closes at once if nothing is under way when refused |
  | `stay` | **Takes nothing; otherwise changes nothing**, and tries again every 60 s. What runs goes on and is recorded. The row stays `lost` until the user ends the agent (2.6, case 1's way) or a daemon that speaks its version comes back |

  **A refused sidecar is given nothing, whatever its `then`.** It has no binding, so it
  sends no `take` and reads no `ask`; and it holds no prompt that it could write later
  (4.4). The earlier sentence of this place, "a refused sidecar writes no held prompt",
  has nothing left to say and is gone with the held prompt (section 15).

  The first time the protocol changes, every running sidecar is a version-1 binary and can
  only do what version 1 knows; with `then` in the frame, which of the three happens is
  still the choice of the daemon that refuses. **Which one that daemon sends is OPEN 4**;
  it is a constant of that later daemon, recommended `close`, and nothing of N2 waits for
  it. The upgrade notes of a version that changes the protocol say what happens to
  running agents.

### 3.3 Sidecar → daemon

Every notice but `hello`, `take` and `head` **is an event row of the sidecar's file first**
and carries that row's `seq` (section 3.5). Those three report the state, and **what they
report was made durable first**: in one input every commit comes before them, so a
`hello`'s `pending` and `head` describe the file after the commit of everything that
input settled (a limit passed while the connection was down, 4.5). Fields beyond N1's
`Notice` are marked +.

| Method | Params | Notes |
|---|---|---|
| `hello` | `protocol`, `agent`, `generation`, `harness`, `state?` (`idle` / `working` / `blocked`; absent before the harness is up), `turn`, `session?`, `runs_model?`, `runs_version?`, `carries` (+: `{what, answers}`, what this binary can carry out: 3.2), `pending` (+: the open requests, each as in `pending_added`), `head` (+: its last `seq`), `file` (+: the file's identity, 3.5), `quota?` (+: `{seq, until?}`, present while the sidecar knows the quota is used up; `seq` is its `quota` event's; section 8.2) | The first frame of every connection. `agent` and `generation` decide nothing: the token does |
| `state` | `seq`, `state`, `turn`, `session?`, `runs_model?`, `runs_version?` | The first after "up" carries the three (X11) |
| `stopped` | `seq`, `reason?` | The harness died or never came up |
| `quota` | `seq`, `until?` | Section 8.2 |
| `take` (+) | `free`, `turn?`, `open` | **The sidecar asks for one delivery and states its situation** ([delivery.md](delivery.md) section 2). `free`: a message can be written now (4.4). `turn`: **the turn a stop can be carried out on now** (4.5; decision 137): the running span, while a harness turn that the harness has named runs in it; absent between spans, and while the running span holds nothing the sidecar can interrupt. `open`: the ids of the open requests. Not an event, no `seq`, never replayed: a `take` that was lost is made good by the next one |
| `outcome` | `seq`, `action`, `how`, `again?` (+) | `how` is N1's `How`, with `refused`. `again`: given once more from the record in answer to `owed` (3.5). For a prompt, done means its echo was read |
| `used` (+) | `seq`, `action`, `turn` | The model's first output that is that prompt's, as its adapter says ([delivery.md](delivery.md) 5; for Codex the first item of the model after the echo, in the echo's turn, 5.2). The event row `used`. At most one per prompt. **One of a message's two evidences**: the echo's `outcome` or this, whichever comes first, makes it "took effect" ([delivery.md](delivery.md) 5; the user's decision of 2026-12-06, which replaces decision 107's two steps in sequence). Which output is a prompt's own is its adapter's to say, by the harness's protocol and never by order in time |
| `turn_ended` | `seq`, `turn`, `how`, `stopped_by?`, `posts` | It names no prompt: it is evidence for a stop taken for that turn, and the moment a message's `reply` is asked ([delivery.md](delivery.md) B3). It moves no message's delivery. `how`: `finished` / `interrupted` / `unknown` (4.5). `posts`: `complete` / `unknown` (N1's `Posts`); always `unknown` for Codex (5.7) |
| `pending_added` (+) | `seq`, `request`, `turn`, `kind`, `summary`, `why?`, `why_kind?`, `source?`, `options` (each `id`, and `label?`) or `form` | X19. The whole request is the event row `request` names (4.3), read from the file. **An option of a kind workriver knows carries its `id` alone and the page writes its text** (the i18n dictionaries; the ids are in 5.5). `label` is only for an option the adapter has no id for: the harness's own words, shown as they came |
| `pending_settled` (+) | `seq`, `request`, `how`: `answered` / `withdrawn` / `gone` | X19 |
| `notice` (+) | `seq`, `text`, `level` | S8: N3's classifier refusal; nothing of N2 posts for it |
| `compacted` (+) | `seq` | |
| `head` (+) | `head` | "The output grew", at most one per 200 ms. Never replayed |
| `closed` | `seq`, `outcome` | S7 |

**How `how` is spelled** **[one-way]** (the daemon of every later version parses it; the
fixtures of N2.1 hold it). An object with one key, or a bare string where there is nothing
to carry:

| `how` | Spelled |
|---|---|
| Done | `{"done":{"prompted":{"turn":1}}}`, `{"done":{"interrupted":{"turn":1}}}`, `{"done":"already_ended"}`, `{"done":"answered"}` |
| Refused (+) | The bare string `"refused"`: the harness refused it outright (an error reply to the write). The error's text is a `notice` event |
| Not written | `{"not_written":"closed"}`, and in that place `"harness_gone"`, `"request_ended"`, `"cannot_read"`, `"in_progress"`, `"nothing_to_stop"` (15.2). `{"not_written":"withdrawn"}` was the record's word for a held request a fresh `owed` no longer held; nothing writes it now (section 15) |
| In doubt | `{"in_doubt":"gone"}`. (`{"in_doubt":"no_echo"}` was written for an answer whose request ended unproved; it went with decision 169, and nothing but tests ever sent it) |

For an answer to a request, which of these is reported when, and what the delivery and the
user's words then are, is the answer's table of 5.5; the request's state is the
request's own table there. No other place maps either.

### 3.4 Daemon → sidecar

| Method | Params | Notes |
|---|---|---|
| `owed` | `requests` | After each `hello`, first, once per binding: every delivery **handed** to this generation that has not ended, close first (runtime.md 12.1 item 2): the daemon orders the set and the sidecar acts on it in that order (it does not order, 15.5). Nothing that only waits is in it |
| (all) | — | **A request is admitted in one place, for `ask` and `owed` alike: on a binding only, and of this generation** (a request of another is dropped and logged). A connection goes through the protocol's phases, and admission reads that one value: **connecting**; **`hello` sent**, its own first `owed` not read: not bound; **bound**, from the moment its own first `owed` is read (that `owed` is the daemon's word that the connection is a binding, and it ends an earlier refusal with `stay`); **refused**, from a `refused` on it: it binds nothing more, an `owed` on it included, and carries nothing more (the next binding's `events` replays what it did not carry). A connection that is not bound acts on no request, of any kind, however it came |
| `more` (+) | — | "Something waits for your agent." No content. The sidecar answers with a `take` |
| `ask` | `request` | **One** delivery, in answer to a `take`, sent after its `handed` is committed |
| `events` (+) | `after` | Once per binding, right after its first `owed`: "send me what follows this position" (3.5) |
| `refused` (+) | `reason`, `speaks?`, `then?` (`close` / `after_turn` / `stay`) | Then the daemon closes. 3.2 |

A request is `{action, generation, what}` with `what` one of `prompt {text}`,
`stop {turn}`, `answer {request, answer}`, `close`, spelled as `how` is **[one-way]**:
`{"prompt":{"text":…}}`, `{"stop":{"turn":…}}`, `{"answer":{"request":…,"answer":…}}` and
the bare string `"close"`. An answer that names an option is `{"option":"<id>"}`; an answer
to a form is the form's own (5.5). A request whose generation is not the sidecar's own is
dropped and logged. A `what` the sidecar does not know is not handed to it (`hello.carries`,
3.2).

**The action id's text** is what N1 built, and from N2 on it is kept in files
**[one-way]**: `prompt:<message id>/<recipient code>` (the recipient as chat stores it:
`human`, `manager`, `teamlead`, `agent:<id>`), `order:<order id>` for a stop, an answer or
a sweep, `close:<thing>` for a close, the id of that close's delivery. Two closes of one
generation are two actions; the sidecar carries out the first, and its `closed` ends both
(delivery.md 5.1).

### 3.5 The event position: nothing lost, nothing twice

- **The sidecar sends in one order, and only rows of its own generation.** It has one
  cursor into its file. The file spans the agent's generations and its `seq` runs on
  across them, while a new generation's position starts at 0; so on `events {after}` the
  cursor is set to **the greater of `after` and the `seq` just before this generation's
  first row** (use the file's current head if this generation has no row yet, or 0 if
  the file is empty). From then on it sends, in `seq` order, the notice of every event row
  above the cursor that has one (4.3 says which kinds do), whether the row was written
  before this connection or after. A row of an earlier generation is never sent: its
  `stopped` or `closed` carries no generation and would be taken for this one's. Before
  `events` arrives it sends nothing but `hello`. So what a connection carries is always a
  suffix of this generation's rows, in order.
- **The daemon keeps what it applied, one position per stream it writes**: a local table
  `agent_position` (key `agent_id` and `stream`, `machine` or `project`; `generation`,
  `file`, `seq`; [data.md](data.md) section 6.3), `agents`' own. **A position is a position
  in one file of one generation**: `file` is the file's identity, 128 random bits made with
  the file (`meta.file`, 4.1) and kept by every later open, given in every `hello` and with
  every page of notices the daemon reads from the file. A stream whose position names
  another generation or another file is at that one's start, 0: so a new generation starts
  at 0 whatever the file's `seq` is, and a file that was lost and made again in its place
  (another identity) is read from its start on each stream, whichever of the two a failed
  unit left behind. No position is ever set back.
- **A notice with a `seq` is applied to a stream only if it is above that stream's
  position**, and that position is written **in the same unit**. An agent's notice is one
  unit of its machine; a manager's is a unit of its machine (the agent's part, the M
  position), then a unit of P (the delivery entry, the P position). So a crash, a store
  fault or a dropped binding between them leaves only the second behind, the next binding
  replays the notice, and only that second unit is done again, whichever failed. A notice at
  or below every position is dropped silently.
- **A notice that 12.3's conditions refuse moves the position all the same**: it was read
  and decided; only a unit that failed leaves the position behind.
- **A unit that fails every time** (not a passing store fault) would drop the binding,
  bind again and replay the same notice without end. A binding that ends on a report counts
  one by that report's `seq` (an outcome given again included, though it is below the
  cursor), and so does a panic while it is applied; a binding that ends normally breaks the
  streak, and so does a binding a later `hello` replaced, once that `hello` is taken. Each
  binding ends once, under one of these causes. The count is a row, `agent_stuck`
  ([data.md](data.md) 6.3), not the consumer's memory, and a daemon's start keeps it. From
  the third binding in a row on the same `seq` of the same generation in the same file,
  **that one report is passed over**, live or from the file: it is
  not applied and each stream's position moves past it, as for a refused notice above.
  Everything else of that sidecar is applied: its events are still asked for, `take`
  works, and a close's outcome is recorded. The agent shows "a report of its sidecar cannot
  be applied" with the `seq` and the error while that generation is the present one and
  its close is not accounted for. What the report said is not applied and is not made up;
  the user can close the agent.
- **A `hello` whose `file` is not the one a position names** is of a file that replaced
  it: that stream is at the new file's start, and every row of the generation in it is
  applied above 0. What the lost rows said is not known and is not made up. A `hello` of
  the same file with a `head` below a position changes nothing: its rows up to the position
  were applied. (The agent's note "its output file was replaced" is not built yet.)
- **A live frame of a generation the row has left ends its binding**, before any other
  exit (a report already applied, or one passed over) and again in every unit that moves a
  position; a frame read from a dead generation's file moves a position only while that
  generation is the row's.
- At a binding the consumer reads the positions in this `hello`'s file and publishes
  `owed`, then, always, `events {after}` from the lowest of them.
- **`hello` is a snapshot and replay is history, and they agree by 12.3's rows**: the row
  takes `hello`'s state and turn; a replayed `state` of that turn or an earlier one moves
  nothing (S2), a replayed `turn_ended` settles the delivery it names and nothing else
  (S6), a replayed `outcome` or `used` settles its delivery (S5). This is how a
  stop's delivery whose turn's end came while the daemon was down ends: no `ended` is inferred from
  `hello`.
- **An outcome given again from the record** (`owed` named a request the sidecar
  has an outcome for) is sent with its original `seq` and `again: true`, and only when
  that `seq` is at or below the cursor (above it, the cursor brings it in its turn). It is
  **not** checked against the position and does not move it: it is applied under 12.3,
  where applying it twice changes nothing. This keeps N1's rule ("a request given
  again is answered from the record") whole beside the replay, and covers a delivery that
  stayed in progress though the position passed its outcome.
- This position is 12.3's "one more thing to match". It replaces no row of that table.

### 3.6 What the entry and the consumer do with a connection

Unchanged from runtime.md 12.1 item 4; N2 adds only: each accepted WebSocket gets its
`Connection` from one counter of the process, never reused; the reader tags every event
with it; a notice on a connection that is not the bound one is dropped and that
connection hung up. (This answers the deferred point about a superseded connection of the
same generation: the notice is told by its connection, not by its generation.)

## 4. The sidecar's file, its action record, and what it holds

### 4.1 The file **[one-way]**

`<data>/agents/<agent id>/output.sqlite`: one per agent, across its generations. WAL
journal, `synchronous = FULL`. Written by the sidecar alone; read by anyone through
`workriver-sidecar`'s reader, read-only (section 7).

**What "durable" means here, and its limit.** A committed transaction survives the
sidecar being killed, which is what section 4.2 rests on. Known and accepted (the
user's decision 123): a loss of power can lose the last committed mark, and then one
message that was written is written a second time by the next generation; nothing is
damaged and nothing is lost. It is not handled.

```sql
meta(key TEXT PRIMARY KEY, value TEXT)                     -- format = 2; file = its identity (3.5)
event(seq INTEGER PRIMARY KEY AUTOINCREMENT,
      generation INTEGER NOT NULL, turn INTEGER NOT NULL,
      kind TEXT NOT NULL, at TEXT NOT NULL, body TEXT NOT NULL,   -- body is JSON
      raw TEXT)                      -- the harness's frame as received, or NULL (below)
  index (turn, seq); index (kind, seq)
action(id TEXT NOT NULL, generation INTEGER NOT NULL,
       kind TEXT NOT NULL,            -- prompt / stop / answer / close
       target TEXT NOT NULL,          -- JSON: the request as asked
       state TEXT NOT NULL,           -- accepted / possibly_issued / done
       outcome TEXT, seq INTEGER,     -- the one outcome (JSON) and its event's seq
       at TEXT NOT NULL,
       PRIMARY KEY(id, generation))
```

**An attempt and its record are of one generation** ([delivery.md](delivery.md) B4): an
action row is keyed by the request and the generation that read it, and a sidecar loads
and consults its own generation's rows only. A request an earlier generation read and did
not write (its row `accepted`, or "not written") is a later generation's to write, under
its own row; the earlier row stays that generation's evidence.

**What a row means is part of the format: the key `(id, generation)` is format 2.** Format
1 keyed an action row by its id alone, so a reader of format 1 takes another generation's
row for this one's, and reads "no mark" where there is one. **The boundary: format 1 was
never released; no installation has a file of it.** So no file is migrated: a file of
format 1, as of any other format this version does not know, is not opened for writing
(below), and **every reader meets it as unreadable** (no evidence: a delivery it would
decide ends `unknown`, never "no mark", 4.2). No writer changes a file's format in place,
so a reader that opened a file reads it in that format to its end.

A file whose `format` this version does not know is not opened for writing, and nothing
is written to it: the format is read before anything else is done to the file, the
journal mode included. The sidecar logs the reason and exits with a status of its own
(74, **[two-way]**). **It does not report `stopped`**: that notice is a row of this file
first (3.3), and this is the file it may not write. (The text had both; the check of
slice N2.1 found that they cannot both hold.) The daemon learns of it as of any sidecar
that exits before "up": the child's exit, `observe` (2.6), a failed launch (2.7). The
reason is in `sidecar.log`. Nothing is ever deleted from the file.

**`event.raw`: what the harness returns is kept whole** (the user's decision 98:
«sqllite不要删字段 返回的全部都保存下来»; and decision 99 for streamed deltas:
«我要的就是完整的输出 结果上是完整的原始帧就可以»). **[one-way]**

- **Every frame the sidecar reads from the harness's output, but a streamed delta, is
  kept, as received, in `raw` of one row**: the line as it came, its bytes as text, not
  parsed and written again, so no field is dropped and none is renamed. `body` stays
  what 4.3 says: the mapped fields are how the core, the daemon and the page understand
  an event, and they do not change.
- **A streamed delta keeps its mapped text and no `raw`** (decision 99, the former
  OPEN 12). A delta is a frame that carries one piece of an item's text or output while
  it streams, and gives `delta` rows only. What the user wants kept is the complete
  output, and that is the frame of the **completed item**, which is kept whole and holds
  the whole text and output. So a `delta` row's `raw` is always NULL, and **an adapter
  may join the pieces of several delta frames into one `delta` row** (4.3). What is not
  kept: how the text was cut into pieces and when each came (the envelope of a delta
  names the thread, the turn and the item, which the completed frame names too). The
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
  row no frame gave (`prompt`, `outcome` of a request never written, `closed`, a `state`
  the core derived) has NULL.
- **"As received" at the edges.** `raw` holds the line's bytes whether or not they are
  valid UTF-8: the column is declared TEXT, SQLite stores the bytes as given, and the
  reader hands them back as bytes (the page shows a byte that is no text as a
  replacement mark). A line longer than the line reader's bound is cut there by the
  reader before the core sees it: `raw` then holds that head and not the line, which is
  the stated limit of "whole". The bound is **[two-way]**: 64 MiB, against a largest frame
  of 35,885 bytes in a full run of the use cases (M11: a reply to
  `experimentalFeature/list`).
- **Opaque and harness-specific.** The core does not read it: it is handed the line
  together with the facts the adapter made of it, and stores it. The daemon never parses
  it, and nothing of workriver's rules depends on it. Whoever reads it reads Codex's (or
  Claude's) own format, of the version in that generation's `launch` row.
- **What it does not hold**: what workriver writes *to* the harness (a prompt's text is
  its `prompt` row, an answer its `action` row); the harness's error output, which is
  not frames and is `notice` rows whole already (2.4).
- It is written in the same transaction as its row (for a `delta`, the batch of 4.3).

**What was kept before decision 98, and what "everything" adds** (Codex):

| The frames | Before | Now |
|---|---|---|
| A server request of the three approval kinds, and a question | Whole, as `native` of the `request` row | The same, and `raw` |
| A frame the adapter has no kind for; a server request it refuses | Whole, as `native` of an `other` row | The same, and `raw` |
| An item started or completed (a message, reasoning, a command, a file change, an MCP or web call) | The mapped fields of `message`, `reasoning`, `tool`. Dropped: every other field of the item (for a command: its actions as Codex parsed them, its duration and times, its source, its process id before decision 97) | Whole |
| **Streamed deltas** (a message's text, a command's output) | The text added, as a `delta` row. Dropped: the envelope (the thread, the turn and the item it names) | **The same as before: mapped text, no `raw`** (decision 99). The completed item's frame, in the row above, is whole |
| A turn started or completed | A `turn` row's mapped fields | Whole |
| **Notifications the adapter reads and makes no row of**: token usage after each step (only the last of a turn went into its `turn` row), a rate-limit update (it only prompts a read), `serverRequest/resolved` (it gave `settled`), a thread's start, a deprecation notice | Not kept, or one mapped value of them | Whole, as `frame` rows or on the row they give |
| **Replies to our own requests**: to the handshake, to the thread's start or resume, to `turn/start`, to an interrupt, to a rate-limit read, to the retry call of 5.5 | The mapped values (`launch`, an `outcome`, `quota`) | Whole |

**What it costs.** From the frames the Codex probe kept (a selection of 198, not whole
traces, so these are sizes of a frame and not of a day): a delta about 250 bytes, an
item about 430 to 500, a turn's end about 540, a usage update about 510, a reply about
290. The mapped text of a delta is a few characters. So:

- The file grows by about as much again as it holds: one frame of some hundred bytes
  beside each row that is not a `delta`, and a `frame` row for each notification that
  gave none. A completed item repeats the text its deltas streamed, as its mapped row
  already does. A request's frame and an `other` row's are in the file twice, as
  `native` and as `raw`: small, and left so.
- **Deltas add nothing** (decision 99). Had they been kept, they would have been almost
  all of the cost: a delta's frame is about fifty times its text (a message of 2,000
  characters in pieces of about four is some 500 frames, about 125 KiB for 2 KiB of
  text). An estimate, since the size of a piece was not measured; it no longer decides
  anything.

**Secrets.** A frame can carry what a tool printed, a file's content in a diff, an
account's name in a reply. That is already so of the output's mapped rows, and `raw`
adds no new kind of content, only the whole of it. The file stays what it was: local, in
a directory of mode 700, never synced, read through the same authorization as the
output (section 7). **Of workriver's own tokens, what is known**: workriver writes the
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
generation (runtime.md 12.2), is `<data>/agents/machine.sqlite`, the same `action` table,
written by the daemon's sweep alone, **with one row per id** (a unique index on `id` beside
the table's key): a daemon's action is found by its id alone, whatever generation a request
names (6.0, B4); a launch's id names its generation.

### 4.2 The three states, and what is durable before what

**The file holds evidence, not the state.** A delivery's state is one column in the
daemon's database ([delivery.md](delivery.md) section 3), written by the daemon alone.
The sidecar's file says what the sidecar did and saw: that it was about to act (the
mark), that the echo was seen, that output was seen, how a turn ended. The daemon writes
the state from the sidecar's reports while it lives, and from this file when it is dead.

`action.state` says how far **the sidecar's own write** went and is exactly inputs.md
1.3's three. `outcome` is the request's one outcome, set once (a later promotion aside),
spelled as `how` is in 3.3: with `accepted` it is "not written" and why; with
`possibly_issued` it is "in doubt"; with `done` it is what the harness confirmed, or
`refused`. **An action row has one reader, `Reader::evidence(generation, action)`**: the
row of that generation (a row of another is not this attempt's), and the `used` row that
follows its echo. **The evidence of a delivery is the rows that match its whole identity:
its generation, its action, and the turn its echo names on this row** (decision 107). A
`used` counts when it names all three; one that matches another identity (another turn,
another action) is evidence of nothing and does not end the search for the one that
matches. It gives what the file shows: an outcome set, the outcome; a message
echoed, its turn, and with a `used` row of that turn the output; `possibly_issued`, a mark; a
row read and nothing more, or no row, no mark; a file that cannot be opened, unreadable.

**A stored row is decoded once, into the whole record its kind writes, or into nothing**
(`notice.rs`): a body that is not that record (torn, not an object, a field missing or of
another type, a number out of its range) is unreadable, and so is a row whose header is
not of its columns' types and ranges (`generation`, `turn`, `kind`, `at`, the body's
text): the page reader gives it as its place alone. A failure of the read itself
(SQLite's) is another thing, and stays an error. The notices sent live, the replay,
the dead generation's notices and `evidence`'s `used` all come through that one decoding.
An unreadable row is evidence of nothing, and a position moves past it.

| Evidence | Where it is in the file |
|---|---|
| About to act | `action.state` `possibly_issued`, committed before the first byte |
| The echo was seen (a message is taken) | `action.state` `done`, outcome prompted with its turn; the `outcome` event row |
| Output was seen (a message took effect) | The `used` event row, naming the action and the turn |
| How a turn ended | The `turn` event row: how, `stopped_by` |
| An answer was taken; a request settled | The `outcome` and `settled` event rows |
| The processes are gone | The `closed` event row and the close's `action` row |

Each step is one committed transaction (so synced to disk) **before** the next begins:

| # | Step | Durable before |
|---|---|---|
| 1 | The request is read: its row `accepted` | Anything is decided about it |
| 2 | **`possibly_issued`** | **The first byte of it is written to the harness** |
| 3 | The write to the harness's input | — |
| 4 | The harness's confirmation is read: `done`, the outcome, and the outcome's event row, in one transaction | The notice is sent |
| 5 | The notice | — |

The crash points of README 9.1 item 23, for a sidecar that is killed (its harness goes
with it, so each is settled by the daemon from the file of a generation known dead,
[delivery.md](delivery.md) section 5.2):

| Killed | The file says | The delivery ends |
|---|---|---|
| Before 1 | No row | Message: back to `waiting` ([delivery.md](delivery.md) row 14a). Answer: `moot`, `request_ended`. Stop: `moot`, `turn_ended`. Close: the daemon carries it out |
| After 1 | `accepted` | The same |
| After 2 or 3 | `possibly_issued` | Message: `unknown`. Answer: `unknown`. Stop: `unknown` (decision 121). Close: the daemon carries it out |
| After the harness took it, before 4 | `possibly_issued` | The same: the safe side. It was taken and is shown "cannot be confirmed" |
| After 4, a message | `done`, prompted (the echo); or a `used` row; or both | `effect`: either is enough |
| After 4, an answer | `done`, answered | `effect` |

And for the daemon killed at any point while the sidecar lives: what was handed is in
`owed` at the next `hello`, and the row above decides, in the sidecar.

**What the daemon reads of a generation known dead**, before the agent's next generation
is claimed, in this order:

1. **The event rows of that generation above its position**, with the same reader, applied
   as the notices they are (an `outcome`, a `used`, a turn's end with its `stopped_by`, a
   request settled). They are of the same generation and name their action or their
   turn, so they are evidence like any report. The position moves with them. **They come
   through the bounded page of section 7, rows and bytes**, read by `Reader::notices`: a
   row larger than a page is read whole only alone, first in its page, when its kind may
   have a notice, and is passed unread otherwise; a row that cannot be decoded gives no
   notice and the position goes past it. **A `used` row is joined to its echo by the
   action row** (`evidence`, above), never by an echo notice the daemon holds: that notice
   may be the one row that could not be read. A `used` that matches no delivery of that
   generation (an action the daemon never handed it, or a turn its echo does not name)
   contributes nothing: that delivery is left to step 2, where it ends `unknown`, and the
   replay goes on. (A live report naming an action the daemon never had is still a fault
   of the protocol.) **The position saved is the last row read, whether or not it gave a
   notice**: a page that ends with an unreadable row moves it past that row.
   (This was "not built in N2" in the earlier text; the settling of a dead generation
   needs it now: a `used` row that was written and never sent decides between "took
   effect" and "cannot be confirmed".)
2. **`evidence`** (the one reader of an action row, above) for each delivery still
   `handed` or `taken`, by the table above.

Nothing else is read, and nothing is inferred. **A file or directory that cannot be read,
or is gone, is no evidence: a message, an answer and a stop end `unknown`, and the agent
may be started again** ([delivery.md](delivery.md) section 5.2). It never holds
the agent. For a file that is read, by the rules that already stand:

| Still in progress after step 1 | Ends |
|---|---|
| A message with its turn's end applied | By that end; its `reply` is `ended`, never `answered` or `not_answered` |
| A stop whose interrupt is recorded (`done`, interrupted), its turn's end not in the file | `unknown`: the turn ended with its generation, and nothing shows whether the stop ended it (decision 121) |

### 4.3 The event kinds **[one-way]**

The body is what the adapter makes of the harness's frames, in workriver's own terms: no
reader of the file's bodies knows a harness. The list may grow; a kind's meaning does not
change. The frame itself is beside the body, in `raw` (4.1).

| Kind | Body | Its notice |
|---|---|---|
| `launch` | `harness`, `version?`, `model?`, `session`, `resumed`, `guide?` (the hash of the session's recorded guide, 5.1), `pid`, `start` (null when it could not be read), `pgid`, `sid`, **`boot`** (2.4; absent when it could not be read, and then nothing this generation recorded ties anything) | — (the first `state` carries what X11 needs) |
| `state` | `state`; on the first after "up" also `session`, `runs_model?`, `runs_version?`, so that a replay gives the notice X11 needs | `state` |
| `prompt` | `action`, `text`, `guide?` (the hash of the guide put before the text, 5.1) | — |
| `message` | `item`, `text`, `phase?` | — |
| `delta` | `item`, `text`: what was added since this item's last row | — |
| `reasoning` | `item`, `text` | — |
| `tool` | `item`, `tool` (`command` / `file` / `mcp` / `web` / `other`), `phase` (`started` / `completed`), `title`, `input?`, `output?`, `exit?`, `diff?`, and **`pid?`, `start?`, `sid?`, `leader?`**: the command's own process (below) | — |
| `request` | `request`, `kind`, `item?`, `summary`, `why?`, `why_kind?`, `source?`, `options` (each `id`, `label?`, `payload`: the harness's own answer for it, kept as it came) or `form` (the one that is not there is null), `native`: the whole request as the harness sent it, `expires?`: the time at which the sidecar settles it if nobody has answered (4.5; only a request with a time limit has it) | `pending_added` |
| `settled` | `request`, `how`. Which option was answered is not here: it is the `target` of the answer's row in `action` | `pending_settled` |
| `outcome` | `action`, `how` | `outcome` |
| `used` | `action`, `turn`: the model's first output that is that prompt's (5.2). Written once per prompt, in the transaction of the output row that is the evidence | `used` |
| `turn` | `phase` (`started` / `ended`), `how?`, `stopped_by?`, `posts?` (as `turn_ended` sends it), `usage?`, `diff?` | `turn_ended`, for `ended` |
| `quota` | `until?`, `text?` | `quota` (and `hello.quota` while it holds, 8.2) |
| `notice` | `text`, `level`, `show`: whether the user must see it | `notice`, only where `show` is true |
| `compacted` | | `compacted` |
| `stopped` | `reason?`, `group`: what the end of the group's members left (2.8) | `stopped` |
| `closed` | `outcome` | `closed` |
| `other` | `native`: a frame the adapter has no kind for, whole | — |
| `frame` | Empty (`{}`): a frame the adapter read and made no event of. The row is there for its `raw` (4.1) | — |

The table says what is in the file, after the check of slice N2.1; a reader ignores a
field it does not know. Not yet written by N2.1's core, and N2.4's to add with the way
for the adapter to give them: `guide` in `launch` and in `prompt`, `usage` and `diff` in
`turn`, `expires` in `request`.

**A command's process, in its `tool` rows** (the user's decision 97; the idea is the
user's: «codex的事件不是记录在sqllite里吗？»). Three optional fields, named as the `launch`
row and `harness.json` name theirs **[one-way]**. (Since decision 98 the harness's own
`processId` is in `raw` as well. The sweep does not read `raw`: it needs these as mapped,
named fields, with the start time and the session that no frame has.)

| Field | Is | Written |
|---|---|---|
| `pid` | The process id the harness gives for the command (an integer) | By the adapter, when the harness's frame has a field that was shown to be the system's process id of that command. **The Codex adapter writes none**: `processId` of a `commandExecution` item is a string of digits that named neither the command nor its shell in ten runs of ten (M6, 0.174.0; null at `started` for a command that waits for an approval). So a Codex agent's `tool` rows have none of the four fields, and what 6.4 does by them finds nothing for it (14.1.3, "The command's process") |
| `start` | That process's start time, in the form `harness.json`'s `start` has (2.4) | By the sidecar, read from the system when the row is written. Absent when the process is already gone or cannot be read |
| `sid` | That process's session (`getsid`), an integer | The same |
| `leader` | The start time of the session's leader (the process whose pid is `sid`), read after `sid` and followed by a second read of `sid` that gives the same | The same. Absent when the leader is gone or cannot be read: such a row ties nothing (6.4) |

The adapter gives `pid`; the loop around the core reads the other three when it writes the
row (the core reads nothing itself, 4.4). **It writes `start`, `sid` and `leader` only when that
process is, at that moment, under the harness by the parent walk of 6.1** (the harness
lives then, so the walk is certain): the pid came in a frame, and a number that was
reused between the frame and the read would otherwise put another process's session
into the record. **This walk is what makes a recorded session evidence** (6.0, A1); the
rows are read under the `boot` of that generation's `launch` row. **A start time is
written as the merged code reads it** (macOS: microseconds of the calendar at the
process's start; Linux: microseconds since the boot, made from the kernel's ticks and
the system's tick rate), in `harness.json`, the `launch` row and here alike, and compared
as that number. A row written before this rule has no `leader` and no `boot` above it,
and ties nothing. Decision 97 names one
field, the process id. `start`, `sid` and `leader` are this
design's additions to it: `start` because the decision asks for a check by start time,
`sid` because not every harness's tool shell need lead its own session, `leader` because
the command's own start says nothing of a session it does not lead. A row may have
`pid` alone. A `started` row and
its `completed` row may each carry them; a reader takes any row of the item that has all
four. Nothing is sent to the daemon for it: the frames do not change. What it is for is
6.4.

Any body may carry `source`: the harness's own sub-agent the frame came from. Rows of
`delta` are batched: the sidecar commits pending output rows at most every 100 ms; a row
that has a notice, and every `action` step, is committed at once.

### 4.4 What the sidecar holds, and when it takes

The sidecar is one loop, one thread: it takes the next of a frame from the daemon, a line
from the harness, a timer, the harness's exit. So "when it is read" is one place.

**The core is a function of one input.** Everything of sections 3.5 and 4 (the record,
turns, the cursor, the situation) is in a core that is called with one input (a frame of
the daemon, a line of the harness, a timer, the harness's exit, a connection made or lost)
and returns what follows: the transactions to commit to the file, the bytes to write to
the harness, the frames to send, the timers to set, the processes to end. It reads no
clock and no socket itself. The process is the loop around it that performs these. So a
test can drive the real core one step at a time, in any order it chooses, and N1's
invariants test can hold it in the stand-in's place (14.1, N2.2).

**The sidecar holds no queue.** It holds what it was given and has not finished: **at
most one message**, which it is writing or has written; and the stops, the answers and
the close of its generation. Nothing in it waits for a later moment to be written.

- **`free`** is the sidecar's own judgement, all of: the harness is up; nothing is under
  way (4.5: no harness turn runs, no request that holds is open, no prompt is written and
  without its end); the sidecar does not know the quota to be used up (8.2); no close was
  read.
- **It sends `take`**, with `free`, the turn that can be stopped now (4.5) and the open
  requests: after it has bound and read `owed` and `events`; when its situation changes
  (**the harness comes up**, a span begins or ends, **the harness names its turn** or
  that turn ends, a request opens or settles, a prompt gets its outcome, the quota comes
  back); when it reads `more`; and after each `ask`. (The harness coming up is in the
  list because a message can wait for an agent that was just started: without it nothing
  would be taken until the next `more`. The harness naming its turn is in it because a
  stop can wait for exactly that: decision 137.) A `take` is a statement of the present,
  not an event: it is not recorded and not replayed. Not connected, it sends none.
- **A request it has a row for is never written again.** An outcome set: sent again
  (3.5). Waiting for its own write's confirmation: nothing. This is "one effect for a
  request given twice", by `action.id`.
- **A request it has no row for is new**: step 1 of 4.2. There is no other answer for an
  unknown id, and no message asks about one (runtime.md section 2).
- **A prompt is written when it is read.** The sidecar asked for it while free, so
  normally it still is. If it is not (the harness began a turn by itself between the
  `take` and the `ask`): the Codex adapter writes it all the same and Codex joins it to
  the running turn, where it is echoed and is `effect` (5.3). After a close was read it
  is "not written: closed" (the delivery: `moot`, `agent_closed`); with the harness not
  up, "not written: harness gone" (the delivery waits again, in the daemon's database,
  for a later generation: [delivery.md](delivery.md) row 14a; a delivery is never handed
  again to the generation that reported it not made). **Row 14a is every "not written" in
  which no attempt was made and the object is not gone**: harness gone (a message),
  cannot read (any kind), in progress (a second stop of a turn, a second answer to a
  request), nothing to stop (a stop, below). **It is never kept to be written
  later.**
  This is the user's decision 116: "between turns" is the condition under which the
  sidecar asks, not a principle, and nothing checks it again at the write
  ([delivery.md](delivery.md) section 8).
- **A stop and an answer** are decided when read (5.4, 5.5). **A close** is carried out
  when read (6.1), whatever is under way.
- **A prompt written and not confirmed has no time limit** (decision 87). It stays in
  progress until an event settles it, and the page shows how long it has been in progress
  and that the agent is held at it ([delivery.md](delivery.md) section 7):

  | The event | The prompt's outcome | The delivery |
  |---|---|---|
  | The echo is read (5.2) | `done`, prompted | `effect` |
  | The model's first output in that span | The `used` notice | `effect`, when no echo came before it; else nothing |
  | The harness answers the write with an error | `refused`, the error as a `notice` event | `no_effect`, `refused` |
  | The harness dies, or a close ends it, before the echo | "In doubt, gone" | `unknown` |
  | The sidecar dies | The record says `possibly_issued` (4.2) | `unknown` |

  **Nothing else settles it, and a stop does not** (decision 137; decision 87's list had
  "the user's stop"). While the harness has not answered a prompt it has most likely
  received it and runs it, so a stop that wrote nothing would not be true, and neither
  would "the turn has ended". Such a stop is not handed at all: the `take` states no turn
  (4.5), the stop waits in the daemon's database, and when the harness names its turn
  the sidecar takes again and the interrupt is written. **If the harness never answers,
  the stop keeps waiting and the prompt stays in progress; the way out is the close.**
  A harness that hangs is not detected here: the page shows how long the prompt has been
  unconfirmed, and nothing is settled by that time.

  So no prompt is put "in doubt" while its harness lives and no close was read: "in
  doubt" is `gone` alone, for a prompt, a stop and an answer alike, and nothing writes
  `no_echo` (the value went with decision 169, 5.5). **The reply "no active turn to
  interrupt" says nothing of a prompt** either: it proves the interrupt's write (5.2),
  and a prompt of that span that is still unconfirmed stays in progress. A confirmation
  that still comes after an "in doubt" is evidence that names the action: the sidecar
  sets `done` and sends the outcome. **For a prompt the late echo is evidence enough: the delivery goes from `unknown`
  to `effect`**, and so does a late `used`
  ([delivery.md](delivery.md) row 25; an end never goes back to "in progress").
  **A stop written and not confirmed** has no
  limit either: it is settled by the harness's reply, by its turn's end (5.2), by the
  harness's death or by a close. An answer written gets its outcome when its request
  ends (5.5).

  **A stop that is read**, in the order the checks are made:

  | When it is read | Its outcome | The delivery |
  |---|---|---|
  | A close was read before it | "Not written: closed" | `moot`, `agent_closed` |
  | The harness is not up | "Not written: harness gone" | `moot`, `turn_ended` |
  | The turn it names is not the running span | `done`, `already_ended`: its only meaning | `moot`, `turn_ended` |
  | An interrupt was already written for that span (a keeper that broke B5: it hands one stop of a turn at a time) | "Not written: in progress" (`in_progress`) | `waiting` again (row 14a) |
  | The span runs and no named harness turn runs in it: what the `take` stated has changed since (the harness turn ended and requests keep the span open), or a keeper handed what did not fit | "Not written: nothing to stop" (`nothing_to_stop`): no attempt is made and the object is not gone | `waiting` again (row 14a); `moot`, `turn_ended` at the span's end |
  | A named harness turn runs in the span | The interrupt is written (5.2); `done`, interrupted | `taken`; the span's end decides |

  The same "in progress" for a second answer to one request. If a confirmation or a
  resolution never comes, the user can close the agent.
### 4.5 Turns, as the sidecar counts them **[one-way]** for the meaning

`agent.turn`, a delivery's `turn` and a stop's target are stored, so what a turn *is* must
not change later. It is the sidecar's count, not the harness's:

- **A turn is a span of activity.** "Nothing under way" is: no harness turn runs, no
  request is open, and no prompt is written and without its outcome. A span begins when
  the sidecar leaves that: it writes a prompt; the harness reports a turn started by
  itself; or a request arrives outside any harness turn (N0: an approval 27 s after
  `result`). It ends when nothing is under way again. The count goes up by one at each
  beginning; a generation starts at 0. (A span begins at the write, not at the harness's
  word that its turn started, because the agent is busy from the write on: it is
  `working`, it is not `free`, and the page shows the turn and the message it is held
  at. That a span runs does not say that it can be stopped: below.)
- State: `blocked` while a request the harness waits on is open (not one that holds
  nothing);
  else `working` while anything else is
  under way; else `idle`. A change is a `state` event. While quota is exhausted the
  sidecar writes no `state idle`, even at a span's end. The first such event follows a
  read of `ordinaryUsageAllowed: true` (8.2).
- **A stop is handed only when it can be carried out** (decision 137:
  «sidecar接受停止 不应该是先扣下来 agent回复收到，sidercar执行停止吗»;
  «主服务扣住也一样，就是sidecar没收到回复的时候说我现在不接受吧？»). This is
  [delivery.md](delivery.md) B5 for a stop: an attempt is made only when the object is in
  a condition where it means something, and whoever can touch the object states that
  condition. **The condition is "there is something in this span that the sidecar can
  interrupt now"**, and the sidecar states it as `take.turn`:

  | The running span holds | `take.turn` | A stop of it |
  |---|---|---|
  | **A harness turn that the harness has named** (the adapter gave the fact "the harness's turn, by its id": for Codex the turn id is known, so `turn/interrupt` can be written, 5.2) | The span's number | Handed at this `take`; the interrupt is written when it is read |
  | A prompt written, and the harness has not named a turn for it yet | Absent | Waits in the daemon's database ("not delivered", waiting). When the harness names its turn the situation has changed, the sidecar takes again (4.4) and the stop is handed and carried out |
  | Open requests only: the harness turn they came in has ended, or they came outside one (N0) | Absent | Waits. The span ends when the requests settle, and the stop is then `moot`, `turn_ended`: nothing reached the turn. The user answers the request, or closes |
  | Nothing: no span runs | Absent | It was `moot`, `turn_ended`, when the span ended ([delivery.md](delivery.md) row 9) |

  `free` and `turn` are two statements, not one: a span that cannot be stopped yet is
  still a span, so the agent is `working`, `free` is false and no message is handed.
  **The core states `turn` from one fact it already keeps, "a harness turn runs, by its
  id"**; the adapter's part is to give that fact at the first frame of the harness that
  carries the id (5.2). Whether a harness can end a span that holds no harness turn is
  its adapter's to state (section 10); no adapter of N2 can.
- **A stop that is read is carried out by the adapter**: the core hands it the span and
  the harness turn that runs in it, and the adapter writes the interrupt, in the
  harness's own way. Its outcome is `done`, interrupted (the first step of its evidence),
  and the span's end is the second, as for every stop ([delivery.md](delivery.md) B1). A
  stop that is read when there is nothing to interrupt is not carried out and is not
  reported as if it were: 4.4's table has each case. A stop is `already_ended` in one case
  only: the turn it names is not the running span when it is read. **A stop settles no
  prompt** (4.4): a prompt of the span that is still unconfirmed stays so. If the span
  goes on after the interrupted harness turn (requests still open, or such a prompt), its
  end says what became of the stop (it ended another way: `no_effect`, decision 120).
- **A span's end names no prompt.** The daemon joins it to a stop by the turn it
  stops, and to a message, for its `reply` alone, by the turn its evidence named.
  Several messages can be in one span (decision 116); none is "the" one.
  A confirmation binds the delivery to the span of the harness turn it names; if it is
  the first word of that turn and no span is open, it opens one. A confirmation that
  comes after the span's end (only after "in doubt", which for a prompt comes only with
  the harness's death or a close, 4.4) is its outcome alone: the end
  was reported once and is not reported again, and the delivery goes from `unknown`
  to `effect` by it ([delivery.md](delivery.md) row 25).
- **What waits for a span's evidence belongs to that span**: the stop whose interrupt
  was written. An ended span holds nothing; output
  after it is no prompt's `used`.
- `how`: `interrupted` when a stop is what ended the span, that is, its last harness
  turn ended so; else `finished` (a
  failed harness turn too: its error is a `notice` event). **`unknown` when the span was
  open as the harness died or a close ended it**: nothing shows how it would have ended,
  and a stop taken for it ends `unknown` ([delivery.md](delivery.md)
  5.1, row 23).
- `stopped_by`: the one stop this sidecar carried out on that span, when the span ended
  `interrupted`.
- So "an approval or its resolution after the turn's end" is inside a turn: a request
  still open when the harness's own turn ends keeps the span `blocked` until it settles,
  and a request that arrives later opens a new span.
- **A request that holds nothing** (decision 92; the first is `denied`, 5.5). Every request
  above is one the harness waits on. The adapter may also open a request that nobody
  waits on: an offer to the user, which the harness does not stop for. The adapter says
  so with the fact; the core does not read `kind`. Such a request is open and is in
  `pending_added` and `hello.pending` like any other, takes one answer and settles like
  any other, and **is left out of everything above**: it does not make "something under
  way", the state is not `blocked` for it, it opens no span and keeps none open, it
  holds no prompt back, a stop of a span does not touch it, and `after_turn` (3.2) does
  not close for it. Its `turn` is the span it arrived in, or the last one when none is
  open. It ends with its answer, with what the adapter says of it, **at its time
  limit**, or `gone` with its generation. This adds no meaning to a turn that was there
  before: no request of this sort existed.
  **The time limit** (decision 100). The adapter may give such a request a limit with
  the fact (`expires`, section 10). The core writes the time into the `request` row
  (`expires`: the row's `at` plus the limit) and returns one timer for it. **The limit
  is that instant; the timer only wakes the core.** Before it handles any input, the
  core compares the input's time with the instant of every open request: **if the
  instant is not after that time, and no answer to the request is written and without its outcome**, the
  core settles it: a `settled` row with `withdrawn`, its notice, and nothing written to
  the harness. So an answer read after the instant finds the request ended, `hello`
  does not list it and comes after the commit of that `settled` row (its `head`
  includes it, 3.3), and the order in which the loop sees an answer and the timer
  decides nothing. The loop counts every timer from the time it gave the core with the
  input that asked for it, not from when it performs the effect; a timer that comes
  before its instant asks again for what is left. If an answer was written and has no
  outcome yet, the limit does nothing and that answer's outcome settles the request,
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
- `resume` set: `thread/resume {threadId, cwd, excludeTurns: true}` (measured: the same
  thread comes back with no turns in the reply; a thread of 128 turns resumed in about
  0.1 s). If it fails, or with no `resume`: `thread/start {cwd, model?, …}`. "Up" is the
  reply: `session` is the thread id, `runs_model` the model it names. A resume that fell
  back to a new thread is "up" with the new session and `resumed: false` in `launch`.
- **A `thread/start` that Codex refuses is the launch's failure, and its reason is
  Codex's own message, whole** (`Failed {reason}`, section 10; 2.7 shows a failed
  launch with its reason). **Whatever the error is**: the adapter forwards Codex's
  message and reads nothing out of it. Two such refusals were seen, as examples and
  not as a rule about configurations: in the two runs of F0 whose temporary
  `config.toml` selected a profile (`profile = …`), 0.174.0 answered `thread/start`
  with -32600, "failed to load configuration: legacy profile = "…" config is no longer
  supported; use --profile … with ….config.toml instead". Those two runs have no
  checked point (not triggered, baseline only), so this file does not say that every
  configuration with a profile is refused. workriver reads and changes no file of the
  user's; he reads Codex's sentence on the failed start.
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
  | A resumed thread whose recorded guide is this binary's | Nothing: the thread has it |
  | A resumed thread whose recorded guide is another, or is not recorded (the binary was upgraded; the file was lost) | **Not `thread/resume`'s `developerInstructions`**: the field is accepted and does not reach the model; the start's stay (M10, 0.174.0, as on 0.172.0). While the session's recorded guide differs, the adapter prepends this binary's guide to the next prompt it writes. The delivery's text follows unchanged (chat.md 3.2). The `prompt` event carries the hash in `guide`. Only confirmation of that action makes the hash the session's recorded guide. If confirmation never comes, the next delivery carries the guide again |

  Nothing is written to the harness that is not a request of the daemon: the head rides on
  one.
- The approval mode and the sandbox are parameters of both calls (measured: both accept
  them): `sandbox: "workspace-write"`, `approvalPolicy: "on-request"`, and
  `approvalsReviewer: "user"` for `ask`, `"auto_review"` for `auto`. **This is what the
  two modes mean for Codex** (the user's decision 92, the former OPEN 5). `ask`: an
  action outside the sandbox, or one a rule of the user's sends to review, is a request
  the user answers on the page (5.5's three kinds). `auto`: Codex's automatic review
  decides, and nothing of it waits for the user; what it approves runs; **what it denies
  becomes a card with one action, "approve one retry"** (5.5, `denied`), open for 1
  minute and then settled as declined (decision 100); a review that gives no answer in
  90 s is a notice and nothing else.
- **Nothing reads the version.** It is taken from the handshake, recorded and shown;
  a start is not refused for it and no branch of the adapter asks it (14.1.3, "The
  version": decision 161's gate was lifted by the user with decision 169).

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
| Developer instructions on both calls? | Both accept them; only a start delivers them | Above |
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
| When a turn fails at once (the 429), is there still a `userMessage` echo? | Yes: both `userMessage` notifications carried the action id, before the usage error and the failed turn | 5.2 stands: a prompt is confirmed apart from the model's success |
| Besides an interrupt, what can resolve a server request before its response while the turn continues? | For the three approvals, nothing seen: each stayed open through 105 s of silence, through the automatic review's 90 s and through a steer of its turn, and resolved only after an interrupt. **An MCP server withdrew its own form**: its tool returned, the turn completed, and `serverRequest/resolved` came after the turn's end. A model's question waited 30 s unanswered; its frame had `isBlocking: false` and `autoResolutionMs: null` | 5.5: a request is over at its `resolved`, whoever ended it. **Not verified**: that nothing but an interrupt withdraws one of the three (none seen is not proof of none) |
| Does `account/rateLimits/updated` arrive for a signed-in account while no turn runs? | None in 60 s before and in 60 s after one live turn; two during it | 8.2: while idle the reads are the only signals. **Not verified**: a push at a reset, or after use from another client |
| Does a refusal by Codex's own automatic review come to the client as a request a person can answer? | **No.** A review-started notification, `item/autoApprovalReview/completed` with `denied`, then the command `declined`; the turn went on. With the reviewer silent: `timedOut` after 90 s, the command failed with no exit code, the turn completed. No request in either. Under `ask` the command request stayed open through 105 s of silence. A human approval timeout is unverified | A denial is a `denied` card and a timeout a `notice` (decision 92; 5.5). The reviewer was scripted. **Not verified**: a live reviewer refusing a real action. The client's `thread/approveGuardianDeniedAction` was measured after N2.0, by the retry probe (5.5) |
| Managed settings and a shell's start-up files against the environment set above | A start-up file wins (above). No managed requirement on this machine | Above. **Not verified**: a managed device |

### 5.2 The mapping

| Asked | Written | Confirmation | Outcome |
|---|---|---|---|
| `prompt {text}` | `turn/start {threadId, input: [{type: "text", text}], clientUserMessageId: <action id>}` | **The echo, and only it**: `item/started` or `item/completed` of a `userMessage` whose `clientId` is the action id (its `turnId` gives the turn). **The success reply to that `turn/start` is not the confirmation**: it is kept in the file and moves nothing of the prompt (it can be the first word that names the harness turn: the `stop` row). It can come before the item, and only the item carries the action id (the user's decisions 102 to 107; before, either counted, whichever was read first) | `done`, `Prompted {turn}`: the message is `effect`. An error reply to `turn/start`: `refused`, with the error as a `notice` event. No time limit (4.4). **And `used`**, once, the other evidence, which moves nothing after the echo: the first item of the model that starts after the echo in that harness turn (an agent message, reasoning, a tool call or a command; not the `userMessage` and not a request of ours; for a prompt that joined a running turn an item begun before the echo does not count, [delivery.md](delivery.md) section 8). Which item kinds count is the Codex adapter's list (14.1.3, commit 5), held on the real binary by X1 |
| `stop {turn}` | **Only for a harness turn the harness has named** (4.5): `turn/interrupt {threadId, turnId}` (Codex ends that turn's open requests itself). The adapter gives the fact "the harness's turn, by its id" at the first frame that carries the id: the `turn/started` notification, the success reply to `turn/start`, or the echo, whichever is read first, **once per id** (the reply after its turn has ended must not make it run again; the reply still confirms no prompt). Before that there is no id to write, the `take` states no turn and no stop is handed (decision 137). No harness turn runs when the stop is read → nothing is written (a request still open after its harness turn ended is resolved by Codex itself, 5.5) | The reply `{}` | `done`, `Interrupted {turn}`: the interrupt was written. **The reply "no active turn to interrupt" is the same**: it proves the write and nothing more, of the stop or of a prompt, and the stop is left to its turn's end ([delivery.md](delivery.md) 5.1). Not the running span: `done`, `AlreadyEnded`. The running span with no harness turn in it: "not written: nothing to stop". A second stop of a span whose interrupt was written: no second write, "not written: in progress" (4.4) |
| `answer {request, answer}` | The request is open: the JSON-RPC result for the harness's request id, built from the option named (5.5). Otherwise nothing | **The write done** (5.5): the answer is a reply, and a reply has none. It says that workriver's part is done, not what Codex did with the answer | `done`, `Answered`; not written (`RequestEnded`); or "in doubt" (`gone`), when the harness goes before the write is done |
| `close` | Nothing: the input is closed and the processes are signalled (6.1) | The processes are gone | `closed` |

### 5.3 One effect, and never a prompt into a running turn

Measured: Codex echoes the action id and keeps it in history, **and does not deduplicate**:
the same `turn/start` sent twice ran two turns. And a `turn/start` while a turn runs
**joins that turn** (the reply names the running turn's id).

- **A prompt marked `possibly_issued` is never written again.** One effect rests on the
  record alone: the row is there before the write, and a repeat finds it (4.4).
- **"Not written while a turn runs or a request is open" is the sidecar's own gate** (4.4),
  from its own view: the `turn/started` and `turn/completed` it has read, the requests it
  holds open, and the prompt it has written and not yet seen ended. Codex is never asked
  to refuse.
- **The race that is left**: the harness starts a turn by itself between the sidecar's
  check and its write (measured: it can, with a goal set on the thread), and the prompt
  joins it. Then the echo names a turn that was
  already running. The sidecar reports what happened: `done`, `Prompted {turn: that
  span}`, and the daemon joins that span's end to it by that turn. The delivery is `effect`
  in that span, like any other; nothing is written twice and nothing is
  taken back. The same holds when the sidecar already
  knows it is not free as it reads the prompt (an `owed` after a daemon restart): it
  writes it (decision 116, [delivery.md](delivery.md) section 8).

### 5.4 A turn the harness starts by itself; the turn's end

A `turn/started` with no prompt of ours pending opens a span in which nothing of ours
was taken (4.5). The sidecar's next `take` says it is not free. `turn/completed` gives the status
(`completed`, `interrupted`, `failed`). **It carries no token usage** (its schema has no
such field): usage comes in `thread/tokenUsage/updated`, which names the thread and the
turn. The adapter keeps the last one read for each harness turn and puts it into the
`turn` event when that turn ends.

### 5.5 Approvals

The three approval kinds. Each has `threadId`, `turnId`, `itemId`; the
harness's own request id is reused across launches, so **the request's id in workriver is
the `seq` of its `request` event** **[one-way]** (it is in `approval.request`).

| Codex's request | `kind` | Options offered | The answer written |
|---|---|---|---|
| `item/commandExecution/requestApproval` | `command` | The request's `availableDecisions`, as it lists them. The list comes with `experimentalApi` set and without it (M1). 0.174.0, for a command the sandbox sends for approval: `accept`, an exec-policy amendment object, `cancel`, and **neither `decline` nor `acceptForSession`** (M13). Absent (not seen on 0.174.0; the schema's word alone): the four of a file | `{decision: <the option's payload, as it came>}` |
| `item/fileChange/requestApproval` | `file` | `accept`, `acceptForSession`, `decline`, `cancel` (each answered once, M14). The diff is on the `fileChange` item the request names, and is copied into the `request` event | `{decision: …}` |
| `item/permissions/requestApproval` | `permissions` | `grant_turn`, `grant_session` (the permissions asked, with that scope), `deny` (M15). It comes only with Codex's `features.request_permissions_tool` set, which workriver does not set: a user's own configuration may | `{permissions: <asked>, scope}`; deny is `{permissions: {}, scope: "turn"}` |

- The request is kept whole (`native`) and shown as it is; what the options are is what
  Codex offers (the user's decision of 2026-11-29). **An option's `id` is workriver's
  name for it and the page writes its text** (3.3): `accept`, `accept_session`, `decline`,
  `cancel`, `amend_exec_policy`, `amend_network`, `grant_turn`, `grant_session`, `deny`,
  and `approve_retry` (the one option of a `denied` card, below).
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
  `{questions: [{id, header?, text, options?: [{label, description?}], other}]}` in place
  of `options`: **a flat form**, each question a text, its choices if it has any, and
  whether another answer may be typed (`other`). The answer is
  `{<question id>: [text, …]}`, written as `{answers: {<id>: {answers: […]}}}`.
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
  answer is a stored, synced row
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
  says what is so: it is a message of the agent, a `message` row with its text, its
  frame kept whole, and **no request**: Codex waits on nothing, nothing has an id to
  answer, and so there is no card, no `blocked` and nothing under "needs you". Codex's
  own description says a reply "arrives asynchronously as a new user message": for
  workriver that is a message to the agent, sent the way every message is. Nothing is
  built for it in N2.4. How the user should meet such a question is OPEN 21.
- **An answer is written only for an open request.** A request that has ended: "not
  written (`RequestEnded`)", **whatever the answer's shape**: the request decides first,
  and the shape is checked only against an open request. An answer of a shape the sidecar
  did not state in `hello` is not handed to it: it waits while the request is open.
- **`serverRequest/resolved` says that the request is over. It does not say that the
  answer was taken** (0.172.0: in 4 of 8 races of an answer against an interrupt it came
  before `turn/completed` while Codex logged the request cancelled before it received a
  response. 0.174.0, M18, one race: a command's `accept` and an interrupt written back to back,
  eight runs in each order: in all sixteen `resolved` came once, before the turn's end,
  and the item ended `declined` or `failed`, the turn `interrupted`, also where the
  answer was written first). The notification names
  the thread and the request and nothing else.

  **workriver does not verify what the harness did with an answer** (the user's
  decision 169: «为什么要去证实不证实？ 结束 把状态传过 画面上的agent页面能看到
  teamlead也能看到交付物 不是吗？»). **It records what it did, and what the harness
  said.** What it did: the answer was not written, and why; it was marked, before the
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
  **The mark and the write done are two moments**: the mark is recorded before the
  first byte, the outcome after the write returned; a death between them leaves the
  mark alone, which is "cannot be confirmed" (the table of the file, below).

  **An answer and its request are two records, and each has its own table** (14.1.3,
  rule E, whose one table is the core's). The first table gives, for one answer, its
  receipt and what the user reads of *that answer*. The second gives the request's
  state. A receipt is given per attempt, and three of them before the request is even
  looked up; a request is settled once. They are also 3.3's spelling, the recovery
  rows of inputs.md section 4 and the page's words ([page.md](page.md) 8.3, 8.4, 9).

  *The answer.* Rows 1 to 5 are the guards of `Core::answer`, in its order; the first
  that holds returns, and nothing after it is looked at.

  | # | The core finds, or the adapter says | Given by | The sidecar reports (`how`) | The answer's delivery | The user reads |
  |---|---|---|---|---|---|
  | 1 | The sidecar has read a close of its generation (`closing` is set). The request is not looked up | `answer`, first guard | `{"not_written":"closed"}` | `moot`, `agent_closed` | "not delivered: the agent is closed" |
  | 2 | The harness is not up: starting, ending (after a close, or after the adapter's `Failed`), or gone. The request is not looked up | `answer`, second guard | `{"not_written":"harness_gone"}` | `moot`, `request_ended` | "not delivered: the request has ended" |
  | 3 | The request is not among the open ones: it was settled, whichever way | `answer`: `open.get` | `{"not_written":"request_ended"}` | `moot`, `request_ended` | "not delivered: the request has ended" |
  | 4 | Another answer to that request is written and has no outcome | `answer`: `open.answer` | `{"not_written":"in_progress"}` | Not an attempt: `waiting` again; `moot`, when the request ends with the first (`already_answered`, or `request_ended` if the first was refused) | "not delivered", with its wait |
  | 5 | The answer cannot be read: its shape; an option the request does not offer; or the adapter wrote nothing for it (a reply of its id could not name one call, A10) | `answer`: the shape, the option, `out.writes` empty | `{"not_written":"cannot_read"}` | Not an attempt: `waiting`, for a later generation (delivery.md row 14a) | "not delivered: this run cannot carry it" |
  | 6 | The adapter gave a write for it; the mark is made, and then the write is given to the harness | `answer`: `set_action(PossiblyIssued)`, `commit`, the write | Nothing yet | `handed`, with no time limit | "in progress" |
  | 7 | The exchange is complete (the write done, for a reply; the result read, for a call of ours); or `Resolved`: the harness says the request is over. The first of them | `written`; `resolved` | `{"done":"answered"}` | `effect` | "answered: <option>" |
  | 8 | `AnswerRefused`: an error reply to a call of ours that is the answer | `answer_refused` | `"refused"` | `no_effect`, `refused` | "did not take effect: the harness refused it" |
  | 9 | A close, or the harness's end, the answer marked and none of rows 7 and 8 yet (the write failed or was cut; a call's reply never came) | `settle_all` | `{"in_doubt":"gone"}` | `unknown` | "cannot be confirmed: the agent went away" |

  **`effect`, for an answer, is the delivery's name for row 7 and nothing wider**:
  the answer's exchange with the harness is complete, or the harness said that its
  request is over. The card
  shows what the user chose ("answered: run and always allow") and no sentence about
  what came of it. Row 9 is the one place an answer is `unknown`: workriver marked it
  and the harness went before the exchange was complete; that is workriver's own lack of a
  word, not a judgement of what the harness did, and what it brings with it (the
  notice to its sender, B7) is as for any delivery that ends so.

  *The request.* Its state is its own `settled` row, written once (`Core::settle`, and
  `settle_all` for what is still open):

  | The request is | When | Given by |
  |---|---|---|
  | Open | From its `request` row until it has a `settled` row | — |
  | `answered` | Its answer is `answered` (row 7), in the same step | `written`; `resolved` |
  | `withdrawn` | `Resolved` with no answer marked; its limit passed with no answer marked; `AnswerRefused` | `resolved`; `expire`; `answer_refused` |
  | `gone` | It is still open at a close or at the harness's end, with an answer marked or without | `settle_all` |

  A word of the adapter that names no open request is logged and settles nothing.

  So an answer refused by row 1 for a request that was `answered` long before leaves
  that request `answered`, and one refused by row 2 while the harness is ending leaves
  its request open until `settle_all` makes it `gone`. Each is the two tables, read
  apart.

  **Read from the file, after a death or a restart, both are read as they were
  recorded, each from its own rows**, and what is recorded is applied before anything
  is inferred:

  | What the file shows | The answer | The request |
  |---|---|---|
  | **The file, or its directory, cannot be read or is gone** | `unknown`, "cannot be confirmed" (delivery.md 5.2): an observation of its own, **never "no mark"** | `gone` |
  | An `outcome` row of the answer (rows 1 to 5, 7 to 9) | That outcome, with its row's delivery and words | Its own `settled` row, as it says: `answered`, `withdrawn` or `gone`. None: `gone` |
  | No outcome, and the mark | `unknown`: the mark is made before the first byte, so the answer may or may not have reached Codex | The same: its `settled` row, or `gone` |
  | No outcome and no mark, in a readable file | `moot`, `request_ended`, "not delivered: the agent restarted and the request ended with it": nothing was written to the harness | The same |

  A notice replayed that the daemon had already applied moves nothing (3.5). On the
  page a card is open while its request has no `settled` row and no longer: a refused
  answer's request is `withdrawn` and its card is closed, before a restart and after.

  **So the last open request of an agent is over at its answer's write**, not at a
  later frame: the agent is not `blocked` while what was approved runs, the card
  folds, and what the daemon holds back for a pending request (inputs.md 2.3: a
  team's finish, `intent done`, the idle reminder) is held back no longer. That is
  earlier than in the text before decision 169, and it is meant: nothing waits for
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
  the harness is gone. The span stays `blocked` meanwhile (4.5). Under `ask`, on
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
  the command, `why` the rationale, `why_kind` `auto_review`, `item` the target item,
  `native` the notice whole, **one option, `approve_retry`**, and **a time limit of 1
  minute** (`expires`, 4.5; below). The card shows the command, its cwd and the
  rationale, the one action "approve one retry", and when it ends. For an
  action that is not a command the fields differ and were not measured: the card shows
  the summary the adapter can make and the notice whole. The agent is not `blocked` and
  its turn goes on; prompts are written as if the card were not there.
- **The answer** is `thread/approveGuardianDeniedAction {threadId, event}`, `event` being
  the assessment as Codex's own terminal builds it from the notice (measured: the
  notice's body sent unchanged is refused with an error). It is a call of ours with an
  id, not a reply to a request of the harness.
- **What it does, and what the card says of it.** It records the user's consent in the
  conversation and nothing else: it starts no turn and runs no command; **the original
  command stays declined**; if the model asks for the action again that is a new tool
  call, reviewed again, and it may be denied again (a new card). So the card's text says
  "approve one retry", not "run it", and says that the retry is reviewed again.
- **What workriver records of the answer is the reply to its call**, matched by our
  own request id: the answer is a call, so its exchange is complete at the reply. The
  reply `{}`: the adapter says `Resolved`, so the
  answer is `done`, `Answered`, its delivery `effect`, and `pending_settled` says
  `answered`; the card closes as "answered: approve one retry". An error reply is
  `AnswerRefused`: the answer's delivery ends `no_effect`, `refused`, the error is a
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
- **Sent once.** The record's one effect holds (4.2, 4.4): the call is marked
  `possibly_issued` before it is written and never written again (measured: a second
  submission adds a second consent). No reply before the harness is gone: "in
  doubt", and the delivery is `unknown`. So one denial takes one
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
    no word to Codex. **No outcome and no reason code is added.** The request ends
    `withdrawn`: that value already means "this request ended with no answer written",
    `pending_settled` carries it, X19 settles the `approval` row with it, and a later
    answer is refused `request_ended` by the rules that stand. "Recorded as declined"
    is that row: a `denied` request, `settled`, `withdrawn`, with no answer; the page
    writes it so (the table above). No answer row is written: workriver still never
    answers for the user.
  - **An answer written before the limit and not yet replied to is not cut off**: the
    timer does nothing then, and the reply (`{}`, or an error) settles the card as
    above. An answer the sidecar reads after the limit finds the request ended: "not
    written (`RequestEnded`)".
  - **Counted from the `request` row's time in the file** (`expires` in that row), by
    the one sidecar of that generation, whose timer it is. **A reconnect and a daemon
    restart do nothing to it**: the daemon has no clock on a card; the sidecar settles
    at the limit whether it is connected or not, the `settled` row is in its file, and
    the notice comes with the replay (3.5), while a `hello` after the limit no longer
    lists the request. **A new generation does not carry it**: there is no sidecar that
    restarts into a generation (D1); the old generation's card is `gone` (X16) and is
    not made again from history (not verified that it could be). **The instant `expires`
    records decides, not the timer** (4.5): every input's time is compared with it, and
    a timer that wakes the core before it (the sidecar's wall clock stepped back, or
    runs another way than the loop's) settles nothing and only asks again for what is
    left.
  - **While the daemon cannot hear the sidecar** the card stays `pending` there past the
    limit, like any request of an agent that is `lost`, until the replay or the
    generation's end.
- **In the daemon it is an approval like any other** (inputs.md 2.3): a row `pending`,
  under "needs you", one answer in flight, X9's message to the user. **Everything that
  reads "an approval is pending" holds for it, for at most the limit**, and none of it
  is special-cased: its agent gets no idle reminder (runtime.md 6), `team finish` is
  refused (README 9.1 item 9), a finished team's teamlead is not closed (permissions.md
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

No sidecar reads history to settle anything: a crash is a dead generation, settled from
the file (4.2). What the probe showed of Codex's own history, for the record:

| | |
|---|---|
| A new app-server can list, read, page and resume the thread | Recovery's first step works (runtime.md 7) |
| The prompt's action id and its turn are in history, the turn as `interrupted` though no stop was sent | It could confirm a delivery that ended `unknown`. **Not used**: a notice of generation G+1 cannot settle a delivery handed to G (permissions.md 7.1, S5), and nothing reads a later generation's history today. So an `unknown` of a dead generation stays `unknown` ([delivery.md](delivery.md) section 7). History that names the action id would be evidence by the same rule, if it were read. The user sees "cannot be confirmed: the agent went away" and the recovered agent's output. Adding it later is one new notice kind |
| An answer written at the crash and one never written give the same history | Never learned from history. The file's mark tells the two apart (4.2): `unknown`, or `moot` |
| The old approval is not asked again after a resume | X16 marks it gone; nothing is stale in the new generation |

Which branch of the action rule (README 9.2's four questions) Codex gives:

| Question | Codex 0.172.0 |
|---|---|
| An echo that names the action | **Yes** (`clientId`) |
| Deduplication by id | **No**: never issued again |
| A restarted sidecar learns how a request or a turn ended | There is no restarted sidecar. The file of the dead generation says what its sidecar had recorded; the rest is "gone" |
| A certain turn for a post | **No** (5.7) |

### 5.7 A post's turn

Measured: the tool shell has the marker and `CODEX_THREAD_ID`; `CODEX_TURN_ID` is empty.
A post by `workriver chat post` therefore cannot carry its turn with certainty (a process
detached in an earlier turn posts with the same environment). So for a Codex agent:
`author_turn` stays empty; `turn_ended.posts` is `unknown`; a message's `reply` is `ended`,
never `answered` or `not_answered`; and a post without a place is refused, so the guide
tells the agent to name the place. This is consequence 16 of README section 10, accepted.
The evidence check saw the same on 0.172.0 (the thread's id right, the turn's empty), and
M5 found the thread's id on 0.174.0; no use case reads `CODEX_TURN_ID`.

### 5.8 Models and quota

- The model that runs: from `thread/start` / `thread/resume`. The list a machine offers:
  harness detection (X13) runs `--version`, and for Codex one short app-server exchange
  (`initialize`, `model/list`), on a thread of its own, bounded at 10 s; a failure leaves
  `models` empty.
- Quota: section 8.2.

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
   | **We made it** | It is the child the reader holds unreaped (the harness for its sidecar, a sidecar for the daemon). Or its identity was written down by the one who knew it, when it was true, under the agent's lock (rule B), with the generation and the boot: the harness's in `harness.json`, by the sidecar that made it; **the sidecar's own in the lock's file, by itself, as the first thing it does with the lock it was born holding** (2.3) |
   | The parent chain down from the harness | The harness lives: each link is taken with its start time and read again after its child |
   | The harness's session | The sidecar holds the leader unreaped: the number is the leader's pid |
   | A marker | The value is read from the process's own environment at this scan, by a complete read (item 4): ours, exactly; the second marker within 6.2's limits. Only for a process no other tie takes |
   | The session of a recorded command | It was recorded by the sidecar when the command's process was under the harness by the parent chain, with the session's leader and that leader's start; and that leader, read now, is the same process |

   **A number that only matches proves nothing**: a recorded pid without its maker's
   record, a session number whose leader is gone, a time that lies before or after
   another. A process found only so is reported `unverifiable`, which shows it to the
   user, and is not signalled.

   **What proved the tie is asked once, when the process is taken into the set**: a set's
   own TERM may end the process that proved it (a session's leader), and what was taken
   while it lived is still ended. A process first seen after the tie's condition has
   ended is not taken; **one first seen at a later moment while the condition holds (the
   harness held: its tree, its session) is taken by that tie, at a rescan as at the scan,
   by the one admission of both, and is not asked for its environment**. **What the candidate itself must still show is read again before
   each signal, and this is the whole list**: its identity (item 3) and account; that it is
   not the daemon the scan named (item 2); and what it was taken by, where that is a fact of
   the candidate's own: its own session for either session tie (a process can leave a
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
   daemon, or standing under it; and being the process that acts.
   - **The daemon is a named identity**: it writes its pid, start and boot into
     `<data>/lock` once it holds that lock (2.1), into exactly that one file as a sidecar
     does (2.3, item 2: one name, no link, the same before and after). Whatever builds a
     set reads it there once its listing is made, and the deadline is asked before that
     read, between its calls and after the last of them. **The read has a quarter of what
     is left of the close's time, one point in time taken before the read is started**: an
     answer is taken only when the read ended by then (the read stamps the moment it ended),
     however soon after it is received; one that ended later, or has not ended, is a daemon
     that could not be read (nothing but the held child is sent to). **An end has one reader
     of it**: a close that joins an end already under way (2.8) reads by that end's reader,
     and while a read of it still hangs no other is started, so the close keeps the rest of
     its time for its sends; once a read has ended, the next is a fresh one. No hold is
     started after the deadline, whatever the read took. One that names a process no longer
     there names nothing. **It is this data directory's daemon and no other.**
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
     this account's rows alone; any other failure of that read fails the listing. A process is under the daemon
     when its parent chain in those rows reaches the daemon, **found by its identity
     whatever its pid** (a daemon that is pid 1 in a container is still found), before it
     reaches this launch's own sidecar, the held leader while it is held, or the root (pid
     0, or a pid 1 that is not in the listing and is not the daemon). A process never
     enters a subtree after its start (an orphan is given to an ancestor: init or a
     subreaper), so what the listing shows of an identity stands for it at every later
     moment. **Under the daemon is known, or it is unknown, and unknown is never
     "outside"**: a process whose chain passes `login`, `sshd` or `sudo` has a known
     answer, its chain read through their rows to the root or to the daemon; a parent that
     is not in the listing (the system shows no row of it: a sandbox that refuses the whole
     table, `hidepid` on Linux, or one gone between two reads), a parent row that started
     after its child's (the chain changed between two reads of the listing), or a chain the
     rows do not end, makes the answer unknown, and a tied process whose answer is unknown is
     `unverifiable` with why and not signalled, at the scan and at every later moment's;
     the held child alone is exempt (the sidecar made it). The walk costs no read: at most
     as many steps as the listing has rows, each a lookup in it, and no environment.
   - **Before each send the daemon is read again**, and it must be the identity the scan
     named: with none named, or another, nothing but the held child is sent to, and the
     outcome says `incomplete`.
   - **What this does not cover, stated**: an environment is never evidence against a
     process. A process of another start that is in this agent's tree or held session is
     ended with it; another start's marker matters only inside a read that admits a
     process by the second marker (6.2).
3. **An identity is read again at the signal, in a form that survives reuse**: pid, start
   time and the boot.
   - **The boot is the system's name for this run of the machine, one that does not move
     with the calendar**: on Linux the content of `/proc/sys/kernel/random/boot_id`; on
     macOS `kern.bootsessionuuid`. (Not the boot time: on macOS it is recomputed when the
     clock is set.) An identity under another boot names nothing. **Assumed**: the
     daemon, its sidecars and the data directory stay in one view of the system's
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
     short of the daemon) is read under that lock while it is held; once it is reaped, or
     its wait failed, it ties nothing new and bounds nothing. What it tied while it was held
     stays tied, each process by its own identity. **A wait that failed is no exit**: that
     child is `unverifiable`, never `ended`, and is waited for apart, never on the loop.
     What of its own took it (its marker, its recorded command's session) still takes it,
     its start known: it is then read and sent to as any process is (its identity, a hold
     of its own), never as the child it was; a later scan looks at it
     again for that. **A stated limit**: the process would have to exit, and its number be given
     to a new process of this account, between the two.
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
     missing.** The evidence of what an earlier generation did (below); for a sidecar's
     close, the daemon's identity (nothing but the held child is signalled). It is
     `done`, says by name what was missing beside the three lists, is not asked again (a
     record that is gone does not come back), and what waits for it goes on: decision
     144's "what cannot be ended does not stop the spawn, and is told" covers what could
     not be looked for in the same way.

   An execution never reports as one that looked everywhere and found nothing unless it
   did. **That a generation never ran is known only from evidence**: its launch's record
   in `machine.sqlite` is there and not marked (rule B, item 5). A generation that is
   marked may have run: with its rows it is looked for by them; with no row of it at all
   (the file gone, unreadable, or empty of it) it is `incomplete`, whatever became of
   it; so is one with no launch record.
5. **One process a signal.** A group is a way to find processes, never a thing to signal.

**Rule B. One hand per agent on its processes: whoever holds the agent's instance lock.**
The lock is `<data>/agents/<agent id>/lock`, an exclusive lock of the open file (`flock`),
so it passes to a child with the descriptor and lives as long as any holder of that
descriptor does.

1. **A sidecar is born holding it.** The daemon takes the lock before it writes
   `launch.json` and starts the sidecar with that descriptor (2.2); the sidecar holds it
   for its whole life. So there is no moment at which a sidecar exists and the lock is
   free, whether the daemon lives or not: **a free lock is proof that no sidecar of that
   agent runs or is about to.** A held one that the daemon does not hold itself is a
   live sidecar **when the lock's file names it and that process holds the lock's
   file**: the sidecar's identity, written by itself (rule A, item 1), a live process,
   of the generation `launch.json` names, with a descriptor of that file open (the
   record alone is one reading of a file; the descriptor is a fact of the kernel about
   that process, and nothing but the sidecar keeps one, item 1's marking).
   Otherwise it is "held, by nothing identified", which is `NotKnown` and no more: the
   descriptor is marked to close at an exec from its creation, in the daemon and again
   in the sidecar before either starts anything, so the only other holder there can be
   is a child of one of them between its fork and its exec, for that moment (2.2). The
   live sidecar is the hand: its close (6.1) signals what its launch ties.
2. **The daemon signals what a sidecar could signal only while it holds the lock itself**:
   the harness a dead sidecar recorded (6.5); what carries the second marker; the
   sessions of recorded commands; what carries the marker of the generation
   `launch.json` names. What carries the exact marker of any other generation is in no
   sidecar's set (A2 drops it from every close), so the lock says nothing of it, and the
   daemon ends it under item 4 alone.
3. **From the sweep before a spawn to the spawn, the lock is not let go.** Every spawn
   has that sweep (section 9; for a first generation it names nothing and ends at once):
   the execution takes the lock, the runtime keeps it when the sweep has ended, and the
   sidecar inherits it. No start and no sweep of workriver's can come in between. **That
   is all the lock excludes**: a process an earlier generation left can still start
   another after the sweep's read; one that shows a marker is in the next list, one that
   shows none is not found (6.1's stated limit). **From the moment that sweep is asked
   until the spawn is made or the launch has failed, the runtime answers `NotStarted` for
   that generation** (2.6, 2.2: the launch state), whether it holds the lock yet, the sweep
   is still put aside for it (item 6), or its record could not be written.
4. **In the daemon, one execution at a time per agent, and one per action id; one worker
   ever passes an action's `possibly_issued`.** One asked for again while it runs starts
   nothing; its end comes. **The record (`machine.sqlite`) is the action**: the target it
   was first asked with, its stage, and its outcome. **It is found by its id alone** (one
   row per id, the record's key), before anything else: its kind, generation, agent and
   entries come from it, and the request's only make a record that is not there. **A
   request that names another kind, generation, agent or entries than its record is
   answered from the record**, never refused, the same for every kind: what the runtime
   reports of it (the `Swept`'s agent and generation, the launch it holds as not started)
   is the record's. The launch's state is no record's: it is set by the ask, the spawn and
   `kill` alone, and only moves forward (2.2). Every asked id has a record, an empty list's too, so its receipt cannot be
   replaced, and **every end of an action is recorded**: a sweep before a spawn whose launch
   was told off while it was put aside, or that found a start since, ends `done` as
   superseded, so its id asked again is answered, never carried out. By its stage: `accepted`, nothing was sent, and whoever is
   asked carries it out; `done`, it is answered from the record; `possibly_issued` with no
   worker of it running (the daemon stopped, a panic, the write of `done` failed), nothing
   is read or sent: it becomes `done` with the outcome written beside the mark, for good.
   **The mark is written once, before the first signal, with the outcome the action has if
   its worker is never heard of again**, made of the decisions already taken: each entry it
   was about to signal `unverifiable`, "interrupted: it may have been signalled"; each entry
   it had already decided not to signal with its own reason; each entry not decided yet
   (a later agent's of a list) "interrupted" as well; and `incomplete`, "interrupted". Ending it is one update: no
   table read, nothing parsed. Who still wants the effect asks under a new id, which reads
   the machine afresh. No instance of the daemon is recorded: the stage decides. **What the
   user sees of it**: after a daemon crash in the middle of a sweep, a process that ignores
   TERM stays until the user ends it from the list (6.3, 6.4) or the agent starts again
   (the sweep before that spawn reads every generation below afresh). The consumer keeps
   no memory of sweeps: the rows say what is owed, the runtime says what runs.
5. **A right is fenced by the generation `launch.json` names**, which is the durable
   count of this agent's starts: it is written under the lock, before the sidecar is
   made. **The fence is a number wherever it can be read**: the generation in `launch.json`;
   and 0 when there is no `launch.json` **and no launch record of this agent is marked**
   (nothing was ever started here). No `launch.json` beside a marked record is a file
   that was lost: the fence cannot be read, which is `failed` and never 0 (rule A, item
   4), so a generation that runs is not taken for an old one. It says "a start of
   that generation was published", not that a sidecar ran. **Whether one may have run
   is in that launch's record** (`machine.sqlite`: marked `may_have_run` under the lock,
   after the write of `launch.json` and before the sidecar is made, 2.2): the mark is
   written before the child exists, so it proves nothing by being there, and **only its
   absence proves that a generation never ran** (rule A, item 4). **The fence is read
   under the lock, in the one hold in which the action acts (item 4), and compared there,
   exactly; nothing of it is kept.** An entry of the list carries the fence it was read
   under, compared with that read: another number, a start has happened since, the right
   is gone, nothing is sent, and the outcome says `superseded`. The sweep before generation g asks besides that the number is below g
   (any number below: a claim that died before it was published leaves the one before);
   a dead generation G's close uses its lock-bound ties only when the number is G (below
   G, that generation was never published and left nothing). A worker that was held up therefore cannot
   act on a later start.
6. **The lock is never waited for with anything held, and "held" is never "no right".**
   The daemon takes an agent's lock in one place, without a wait. Held by a sidecar: the
   execution is put aside until the lock's event (2.6: the one thread per agent that
   waits for it) and then tried again, so a sidecar that has said `stopped` and not yet
   exited delays its generation's sweep and does not cancel it. **One put aside holds
   nothing: not the lock, and not the agent's turn** (item 4 is for executions that
   act), so the force-end that would free the lock, a close, or a later claim is carried
   out while it waits. **The waiter's kernel wait obtains the lock only to let it go at
   once**: it never uses it and never hands it on; it wakes every one put aside, and each
   that is still wanted (its launch not failed or told off) asks for the agent's turn and
   tries the lock in it, then reads its right again (the fence); one no longer wanted ends
   there with nothing sent, and one that finds the lock held again (another took it first)
   is put aside again. Who is first is the turn's, not the order of those put aside.
   Held by the runtime's own execution: the next one of that agent waits its turn. The consumer waits
   for neither: `observe` tries; `kill` needs no lock for a child it holds. **The daemon
   uses an agent's lock only inside that agent's turn**, the look of 2.6 and 6.5
   included: a turn takes it, holds it, and its end lets it go, or keeps it for a spawn
   (item 3), in the one operation that ends the turn and reads whether the launch was told
   off. **A turn is an execution's or a reader's** (a look, the list: one read, nothing
   waited for in it): an execution waits for any turn; a reader waits for a reader's and
   does not wait for an execution's (the look is owed at that turn's end; the list says
   the daemon acts on the agent). So a reader that holds the turn and finds the lock held
   has found a holder that is not the daemon's, but for one instant: the waiter's, between
   its wait's return and its letting go, while it is said to run. **The list judges a
   held lock as it is**: the sidecar the lock's file names, holding the lock's file, is
   shown as the sidecar; a holder not identified while the lock's waiter runs is said as
   the daemon acting on the agent, and only with no waiter running is it "held, by nothing
   identified". The list never shows the daemon's own look, another list's read or the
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

1. The close's row is `possibly_issued` (a close is idempotent on its generation). From
   here nothing of a request is written to the harness; what the adapter writes to ask
   for its exit (step 4) is the one thing that still is.
2. Everything else it was given and has not finished gets its outcome (runtime.md 12.3,
   12.5): a message, an answer or a stop not yet written "not written (closed)"; a
   prompt, an answer or a stop's interrupt written and unconfirmed "in doubt, gone". Then
   the span that was open ends `unknown`, and a stop taken for it (its interrupt answered) ends `unknown` by that
   end ([delivery.md](delivery.md) 5.1, row 23).
3. **A snapshot of the processes tied to this launch, taken now: before the harness's
   input is closed, while the harness lives.** One read of this account's processes
   (for each: pid, start time, parent, session, each process's own values from one call),
   with the rows of other accounts' processes for the parent chains alone (6.0, A2), and
   from it every process of this account that is tied in one of four ways:

   | Tied by | Is | Why it is certain | Measured in N2.0, for Codex on macOS |
   |---|---|---|---|
   | **Its parent** | A child of the harness, a child of such a child, and so on down | The harness is the sidecar's own child and is not reaped, so its pid names nothing else. A process's parent and start time come from one call. Below the first level a parent is taken with its start time and read again after its child: the same process still, so the child is its | The tool shell and an stdio MCP server are the harness's children; the tool's own process is the shell's |
   | **The harness's session** | Every process whose session is the harness's (`getsid`) | A process enters a session only by inheriting it, and the session's number is the leader's pid, held while the sidecar holds the leader | The MCP server: yes. **The tool shell: no, it leads a session of its own** |
   | **Its marker** | A process neither of the two above ties whose marker, by a complete read, is this generation's (6.2) | Only the harness's start gives that value | The tool's process: read. The MCP server: only when the start forwarded it (6.2). **The tool shell: withheld** |
   | **The second marker** (decision 96; 6.2) | A process neither of the first two ties that carries the variable and value the adapter names for this session, and, in the same complete read, no other value of our marker. For Codex: `CODEX_THREAD_ID` equal to the session | The value is this agent's session. Not certain as the other three are: the same session opened outside workriver gives the same value (6.2's limits). An extra clue, not a promise of the harness | The tool's process carries it (measured in the Codex probe, 5.7). MCP servers: not measured. The tool shell: withheld, as its marker is |

   Each is kept as (pid, start time) with the ways it is tied. **The parent relation is
   there only now**: a process whose parent has exited has parent 1, so once the harness
   is gone nothing says any more that the tool shell was its child, and a shell that leads
   its own session with its environment withheld would be in no list at all. **A process
   the first two ties take is not asked for its environment**, whatever it shows or
   withholds (6.0, A1, A2): a workriver an agent started under its harness, on another
   data directory, and its own sidecars and harnesses are in the set and are ended. **What
   rule A's item 2 drops is dropped here, from every tie at once**: the daemon, as
   `<data>/lock` names it, and what stands under it in this read. With that file
   unreadable the set is the held leader alone, and the rest of what was tied is
   `unverifiable` in an outcome that says `incomplete`. **When the harness is already gone at the close
   (2.8), the tree is gone with it and the snapshot is the two markers alone**: the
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
   never signalled** (6.0, A5): the daemon, or a process under it, may be in the harness's
   group (an agent that started this directory's daemon from its shell), and a signal to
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
   processes are listed and between the rows of this account they are read by, before the daemon's
   identity is read and between its calls (its open, its kind, its read; within its share,
   6.0 A2), before each process's reads (a parent chain's links, an environment, and the
   row read when an environment was not shown), before every send, after the daemon's read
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
     generation's marker or the second marker**, in the snapshot or found by a new scan
     at each of the two moments, after pid, start time, account and that marker's value
     are read again by the same standard.

   **Never the sidecar itself** (rule A, item 2): it carries this generation's marker (2.2) and must
   live to write step 8. The leader is in the set by its hold, not by its marker. A
   process tied in several ways is one entry and is signalled once. The daemon and what
   stands under it (step 3) are never signalled, in the harness's group or out of it, and
   a marker scan at a later moment leaves them out by the same rule.
   **A close does not take the sessions of recorded command processes** (6.4): that is
   the crash sweep's, for when the tree is gone; a close has the tree.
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
   by its marker or by the second marker, as before. Finding the others
   would take watching every shell the harness starts, for as long as it runs: a process
   supervisor, which this is not. The same holds for a process without a readable marker
   that the harness starts in the moment between the snapshot and its own exit.
   The snapshot takes no process of another account (for example, a command run with
   sudo) and signals none; the parent chain follows the descendants of this account below
   one through its row (6.0, A2).
8. `closed` with the outcome: the record `done`, the `closed` event, the notice; then it
   exits. A close with something `alive` has still taken effect when the harness is gone:
   the list is in `agent.close_outcome` and on the page, and the user sweeps it.

**Every close takes this one path, whatever became of the harness.** One that was never
started, and one that exited and was reaped before the close (2.8), differ only in what
step 3 finds: nothing for the first; for the second the two markers alone, and steps 6
and 7 run on them. Steps 4 and 5 have nothing to ask or to wait for then.

### 6.2 The marker

`WORKRIVER_AGENT=<agent id>/<generation>/<tag>` **[one-way]** (a process outlives an
upgrade, and the list must still read its marker). `tag` is **the data directory's own**:
12 hexadecimal digits, random, made once by whatever first holds `<data>/lock` (the daemon,
or the development build's `claim` and `seed`) and kept in `<data>/tag`, read from there
at every later start. Never a constant, and never of anything two directories can share:
not of `machine_id`, which two seeds of one seed give alike. So two data directories on
one computer, the same agent and generation in both, never take each other's processes by
the marker. **A stated limit**: a copy of a data directory carries its tag; two copies
served at once are one directory to the marker.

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

**The adapter forwards the marker to the stdio MCP servers of the configuration**, in the
configuration of `thread/start` and `thread/resume`, beside the tool shell's environment
(5.1), and touches no file of the user's. It forwards the marker alone, never a token.
Measured in N2.0: a server whose configuration at the thread's start forwards the variable
has it (by its own report and by the kernel's read); without that it has none. **The use
cases show it for a stdio server of the user's own configuration, at a start and at a
resume** (M7, 0.174.0: the forwarded server has the marker, the one beside it that was
not forwarded has none). **Not verified**: a reconnect of a server, a remote server,
another transport; such a server is tied by its parent and by the session at a close
(6.1) and is in no list after its harness has died.

**The second marker** (the user's decision 96; the idea is the user's:
«CODEX_THREAD_ID 这个环境变量呢»). A harness may put a variable of its own into what it
runs that names the session. Codex sets `CODEX_THREAD_ID`, the thread's id, in the
environment of every tool command (seen in the Codex probe, 5.7; the name is in the
0.172.0 binary beside the shell environment policy). **A process that nothing structural
ties counts as this agent's when a complete read of its environment shows workriver's
marker for this start, or the second marker equal to `agent.session` and no other value of
our marker** (another agent, another generation or another data directory's tag): at a
close (6.1), in the process list (6.3), at the marker sweep of a dead generation (6.4),
and, within the limit below, at a recovery (section 9). The last condition is one rule for
all four: a process that inherited the variable and was started for something else of
workriver's (a sidecar of a test daemon run from the agent's shell, that has left the
agent's tree) is not taken by it.

- **The adapter says which variable and which value** (`Adapter::second_marker`, section
  10: for Codex `CODEX_THREAD_ID` and the session; none for a harness that has no such
  variable). The core, the sweep and the process list know "a second marker", a name and
  a value, and no harness. N3 looks for Claude's: the probe ahead of N3 saw
  `CLAUDE_CODE_SESSION_ID` on the tool processes, the detached children and the MCP
  servers it looked at (10.1, row 6), and ran no sweep by it.
- **An extra clue, never the only tie that is relied on.** It is an internal variable of
  the harness and not a promised interface: a version may drop or rename it, and then
  everything is as it was before decision 96. M5 found it on 0.174.0, at a start and
  at a resume. The value is compared with the session, an id only that thread has: a
  version that drops the variable gives nothing, safely; one that kept the name for
  another value would match no session, and nothing would be found either. So it is
  asked with the harness and the session, on every version (14.1.3, "The version").
- **The same limits as the marker's**: an environment the system withholds, or one that
  was cleared, shows neither. Only this one value is taken from an environment.
- **It does not tell one start from the next**: the session survives a resume, so a
  process of the generation before and one of the present generation carry the same
  value. So it is used only where no later start of that session can have a process:
  at a close of the present generation; at the sweep of a dead generation's close and
  at the sweep before a spawn, **both only with the agent's lock held and the fence
  unchanged** (6.0, B2 and B5: no sidecar of the agent lives, and none was started since
  the sweep was asked). It is never used to end or to
  call a leftover a process of a session whose agent has a generation that is starting
  or alive. **At a close of the present generation it also ends what an earlier
  generation of the same session left** and the sweep before this generation's spawn
  could not end: the same stated limit, and what decision 144 asks of every start.
- **MCP servers**: for Codex not measured for this variable, and probably without it
  (they do not get the harness's environment, above). Nothing counts on it for them.
- Unlike the marker it has no tag of a data directory. A thread id is Codex's own and is
  not made twice, so two data directories do not meet in it; a second marker is used
  only with a value this directory's own agent row or file gives.
- **A stated limit: the same session opened outside workriver.** If the user opens the
  agent's thread by hand (`codex resume <thread>` in a terminal, to look at a dead
  agent), the tool processes of that Codex carry the same value and no marker of ours.
  A close, a crash sweep and the sweep before a recovery end them, and the list shows
  them as the agent's or as leftovers. Nothing in a process says which Codex started
  it.

What the marker on an MCP server is for: with it the server is ended by a close's marker
sweep, is among the agent's processes on the machine page, and is a listed leftover when
its harness or its sidecar died without a close. Without it, it is seen at a close only.

### 6.3 Processes and leftovers, as the machine page reads them

One read of `agents`, made when asked, never polled: every process of this account whose
marker has this directory's tag, as (pid, start, marker), with its command's name, grouped:

| Group | Is |
|---|---|
| An agent's processes | The marker names an agent's present generation, not known dead and its close not accounted for |
| **Leftovers** | The marker names an agent that is not there, a generation its row has left, or a generation that is `stopped` or whose close is accounted for |

**By the second marker** (decision 96): a process with no marker of ours whose second
marker is the session of an agent of this directory is listed too, marked as found by
it, for an agent that has a session. It is among that agent's processes while a generation of the agent is starting or
alive, whichever generation started it (the value cannot say). It is a leftover only
when no generation of that agent is: the agent is `stopped`, or its close is accounted
for. A sweep that names it checks that value again where another checks the marker.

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
entry is listed** (a process of the present generation; a leftover by our marker; a
leftover by the second marker; the harness its sidecar left) is the page's grouping, and
is not in the entry. An entry without these (an order written before this rule) is `unverifiable`; "these" is by
the form: one found by its maker's record is whole without a marker, and is checked
again by that record (6.5's evidence) where another is checked by its marker. **The daemon is
never in the list**: it is named (2.1) and dropped. A sidecar is in it, by its marker, so
that the user can end one that hangs (2.6). **An entry is marked "the sidecar" at the
list's read, and only when two things agree there**: the lock's file names that
identity (2.3), and that process holds a descriptor of the lock's file (6.0, B1). At
most one entry of an agent is so marked.
**The harness a dead sidecar recorded is an entry too, whatever its environment shows**:
with the lock free and `harness.json` naming a live process of the generation
`launch.json` names (6.5's own evidence), it is listed as "the harness its sidecar
left", so that the force-end the page offers in 2.6's case 2 has it to name.

**What no marker shows comes from the last outcome, not from this read**: the
`unverifiable` of a close or a sweep (a recorded command's session whose shell is gone,
decision 145) and its `incomplete` are kept in `agent.close_outcome` and in the sweep's
record, and the agent's line shows them from there, with "could not be confirmed as
this agent's" and the pid.

### 6.4 A sweep, as an event flow

```mermaid
sequenceDiagram
  participant U as the user
  participant I as inputs (X5)
  participant C as the consumer
  participant W as the sweep (a thread of the runtime)
  U->>I: agent_order sweep, the list as shown
  I->>I: order_receipt accepted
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
  session); not the daemon, which is the one the list's read named.
  A process that is gone is `ended`; one that no longer matches or cannot be read is
  `unverifiable` and not signalled.
- **The path of an entry of the user's sweep is chosen at the act** (rule A), by how it
  was found and what the machine shows when the sweep runs, never by how it was listed,
  and never waiting for the lock (item 6's wait is for what nobody asks again: the sweep
  before a spawn, a dead generation's close; the user reads the list again):

  | Found by | What the machine shows when the sweep runs | The path |
  |---|---|---|
  | Our exact marker of generation m | `launch.json` names another generation than m | The marker read again, and nothing more (6.0, B2): no lock and no fence. A start since it was listed changes nothing for it, since its marker names a generation that cannot run again; so it has one answer, listed before a later start or after |
  | All else: our exact marker of the generation `launch.json` names, the second marker, the record its maker wrote | `launch.json` names another number than the fence the entry carries | `superseded` at once, without the lock: a fence only grows, so refusing needs no lock; acting does. An entry listed while its fence could not be read, the fence read now, is refused for that, at once, never `superseded`: a failed read is no answer (rule A item 4); one that cannot be read now either goes to the lock, and is refused as the fence that cannot be read |
  | The same | The fence is the entry's; the lock, tried once, is taken | Each checked again under the lock (the record: `harness.json` still names it, of that generation) and ended |
  | The same | The fence is the entry's; the lock is held | Its sidecar is the hand: the sequence below, only when the order names the sidecar (the entry the list marked as it) and it agrees now. Otherwise nothing is sent: `unverifiable`, "sidecar not identified" (step 2), with "its sidecar holds the agent" when the order names none |

- **Ending a generation that does not answer is one sequence, and at each step one hand.**
  1. The lock is tried, once. **Free** (the sidecar is gone and something it left lives: 2.6
     case 2): the daemon holds it and is the hand; step 4.
  2. **Held: the sidecar is the hand, and the daemon's whole part is one signal to it.**
     **"The sidecar" is believed only when three things agree** (2.3; 6.0, rule A item 1
     and B1), compared field by field before each of the two signals to it: **the entry
     the list marked as the sidecar** (6.3; not any entry that happens to match); **the
     identity in the lock's file**, read now (pid, start, boot, and the generation, which
     must be the one `launch.json` names and the entries' fence); and **that process
     holding a descriptor of the lock's file**, read now. Then TERM to it, which is a close
     by hand (2.5): the sidecar ends its harness and everything its launch ties, writes
     `closed`, and exits, within `T_close`. The daemon signals nothing else meanwhile.
     **No marked entry, no record, a read that failed, or any disagreement: "sidecar not
     identified".** Nothing is signalled
     as the sidecar, and no other process that shows the same marker is taken in its
     place; every entry is `unverifiable` with that reason and stays in the list, and
     the page says that these are for the user to end by hand, one by one.
  3. If the lock is still held 1 s after `T_close`: the record is read again and, as
     before, KILL to the sidecar, which cannot
     then act as the hand; the lock comes free with it. Still held 3 s later: the
     entries not yet settled are `unverifiable` ("its sidecar still holds the agent").
  4. **With the lock, the fence is read, then each entry left is checked again**: gone,
     `ended` (the sidecar's own close ended it); otherwise TERM, 2 s, KILL, 3 s.

  **What naming the sidecar asks for is the close, not a sweep of a list.** The page
  offers this only beside a close of that agent that is accepted (decision 95), and it
  is that close which gives the right to end the whole generation: what the sidecar ends
  on TERM (6.1, a process started after the list was read among it), and what the
  daemon's sweep of the dead generation ends if the sidecar had to be killed, are that
  close's effects and are in the close's outcome. The sweep's own record and receipt hold
  only what the daemon itself sent under it: the signal to the sidecar and step 4's
  named entries, never more than the list. So the scope is the same whether the sidecar
  answers or not.

  There is one durable close outcome either way: the sidecar's `closed` row if it wrote
  one; otherwise the generation is dead and its close is carried out by the daemon as
  any dead generation's (runtime.md 12.2), after this execution, in the agent's turn.
  **Where the system cannot signal safely** (Linux with no pid descriptor) step 4 sends
  nothing, and the receipt says so with each pid: "end it by hand". The agent is free
  when that process is gone, by whatever hand: the next look answers `Dead` (2.6).
- A sweep asked again (the daemon restarted with the receipt in progress, or the consumer
  started again): a record that is `done` is returned as it is; one that runs is left to
  end; one cut short (`possibly_issued`, no worker of it running) sends nothing and is
  `done` with the outcome written beside its mark (6.0, B4): every entry it was about to
  signal `unverifiable`, "interrupted: it may have been signalled", and `incomplete`,
  "interrupted: workriver stopped during this sweep; what it was about to signal is not
  confirmed ended: read the list again". The receipt says that much; the daemon's log says
  the same when it ends such a record. The user reads the list again and sweeps what is
  still there under a new id.
- **The marker sweep of a dead generation's close** is the same execution and record, with
  `Marker {agent, generation}` in place of a list and the close's action id. It ends
  what carries that exact marker. **With the lock and its fence** (`launch.json` still
  names that generation) it also ends what carries the second marker of that generation's
  session (decision 96; by 6.2's rule) and the sessions of its recorded commands, below:
  the runtime reads the harness and the session from that generation's
  `launch` row in the agent's file and asks the adapter for the variable and the value
  (the agent's row is not read for it). **Whether there
  is anything to look by is asked of the launch's record first** (6.0, rule A item 4):
  not marked, nothing ran and nothing is looked for, complete. Marked, and rows of it
  there: by them; one whose rows say it ended before it came up (a `stopped` row and no
  `launch` row) ran no command, and its exact marker is all it left: complete. Marked
  and no row of it at all (the file gone, unreadable, or without that generation), or
  no launch record of that generation: the outcome is `incomplete` ("its record could not be read: what carries no marker of
  ours was not looked for"). **A crash goes by the two markers and by the recorded
  command processes, and by nothing else** (decisions 93, 97): this sweep has no harness
  session and no parent to tie a process to. An MCP server with neither marker readable
  that outlived a harness which died with no close is therefore neither ended nor listed.
- **A crash sweep also takes the session of each command process the dead generation
  recorded** (decision 97), by rule A's last tie. It needs no readable environment.
  Measured: Codex's tool shell leads a session of its own (pid = pgid = sid), and a
  foreground command was alive 2 s after its app-server was killed. From the agent's file
  the runtime reads that generation's `tool` rows that have `pid`, `start`, `sid` and
  `leader` (4.3), under the boot of its `launch` row. For each such session S with the
  leader's start L: **only if a process with the pid S and the start L runs now, in that
  boot**, the processes of this account whose session is S are taken, **whenever they
  were born** (a process is in a session only by being born into it, so no time is
  compared), each but what rule A's item 2 drops: the daemon and what stands under it. No
  member is asked for its environment. They are taken at that one read:
  what is in the set is ended though the leader goes at the TERM, and what appears in S
  after the leader has gone is not added. **With the leader gone at the read, nothing of
  S is signalled** (the user's decision 145): the number may have come round to another
  session whose own leader has exited, and no time and no count tells the two histories
  apart. What then has the session S is reported `unverifiable`, with an empty marker,
  and is shown on the agent's line as "could not be confirmed as this agent's", for the
  user to end by hand. A row without `leader` (the command's process was not shown to be
  under the harness, the leader could not be read, or the row is older than this rule)
  ties nothing. What this finds: the command that ran at the crash, its shell and what
  stayed in that shell's session, while the shell lives. **What it does not find**: a
  job that left the shell's session (the exit probe's survivor) or outlived the shell,
  unless a marker finds it; and a command whose process was gone before the sidecar
  could read it. **For a Codex agent this tie has nothing to read**: Codex's `processId`
  is not a process id (M6), so its `tool` rows have no `pid` (4.3), and what is found
  after a crash is found by the two markers alone (14.1.3, "The command's process";
  OPEN 25). Not verified: Linux.
- **The sweep before a spawn** (decisions 94, 144; section 9) is the same again, under an
  action id of its own, `launch:<agent id>/<generation>`, the generation being the one to
  be started (kept in `machine.sqlite` only; no sidecar reads one). Its record is also
  where the launch's deadline is kept (2.7). **It names every generation of the agent
  below the new one**, whether it died or was closed: for each, what the marker sweep
  above takes. A generation that never ran costs nothing. It holds the lock from its
  first read, and the runtime keeps the lock after it for the spawn (6.0, B3), so
  nothing of the new start exists while it runs and nothing happens between its end and
  the spawn. **A `Swept` of it that arrives for a generation the row has left, or whose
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
  offers "end its processes" on a present generation only beside a close of that agent
  that is accepted and cannot complete (2.6), so the close's row is there whichever way the
  sidecar goes, the row ends `closed`, and recovery leaves it alone (runtime.md 7). A row
  `starting` is no exception: its close is accepted too (decision 86). This is for the
  user's own force-end only: **a manager or a teamlead that really crashed is recovered
  as before** (X10). An agent of any kind can be ended this way; a worker is never
  started again by workriver in either case, and after a force-end by nobody: it is
  closed, and `agent resume` takes only a worker `stopped` with no close accepted
  (permissions.md T17). Its teamlead can start another worker for the task.

### 6.5 The one process the daemon ends by itself (decision 88)

The user's rule stands: ending a leftover process is the user's. The one exception the
user decided is **the harness our own sidecar recorded, when that sidecar is certainly
gone** (2.6, case 2). Both rules hold it as they hold everything else. The tie is rule
A's first: `harness.json` is the maker's own record of the process it made, written
under the agent's lock with the generation and the boot. The hand is rule B's: the look
takes the agent's lock, without a wait, and holds it through any signal; a lock that is
free proves the sidecar gone (6.0, B1); the fence is that `harness.json` names the
generation `launch.json` names.

1. When the lock is taken and `harness.json` names this generation and a live process
   (pid, start time, boot), the runtime keeps the first observation time in memory per
   (agent, generation, pid, start time). This
   gives the harness time to exit after its pipes close. At the first observation at
   least 1 s later, the identity is read again (rule A, item 3) and TERM is sent; the
   send time is kept with the first observation time.
2. At the first observation at least 5 s after TERM, the runtime repeats the same checks
   before sending KILL to the surviving harness. Observations follow 2.6's backoff.
3. The answer is `NotKnown` until the process is gone, then `Dead`.

- **That one process and no other**: no signal to its group, no marker sweep. What else
  that generation left is a leftover (6.3), or is ended by the marker sweep of its close
  (6.4).
- It is not a sweep and has no receipt or record: a signal to a process that is checked
  first can be sent again. After a daemon restart the first sighting starts the grace
  period again. Each signal is logged.
- **A record that does not prove, proves nothing**: an identity of another boot names a
  process that is gone (`Dead`); one that is not whole (no `boot`: no released version
  wrote such a file) or whose boot cannot be read now is `NotKnown` while a process has
  that pid; one that names the daemon is never signalled (rule A, item 2).
- **Where nothing may be sent** (not this account's; no pid descriptor on Linux), or the
  process is still there after the KILL: nothing more is tried, and the page keeps case
  2's line with the pid. The user's force-end (6.4) is the way out where a signal can be
  sent, and ending that process by hand where it cannot; either way the next look
  answers `Dead` once it is gone.
- **Never the sidecar** (decision 88): a sidecar that holds its lock, whether it answers
  or not, is ended by the user's sweep alone (2.6 case 1, 2.7).

## 7. Output: who writes, who reads

- **Writes**: the sidecar, and nothing else, ever.
- **Reads**: `workriver-sidecar`'s reader opens the file read-only (WAL lets it read while
  the sidecar writes) for `agents`' "read output", which the entry authorizes as any read
  (a blind worker's scope included). Pages are bounded: by `seq` (after or before a
  position), by turn, by kind; at most 500 rows or 4 MiB a page; opening at the end reads
  from the end. **A read does not return `raw` unless it is asked for** (decision 98):
  the pages the conversation is drawn from select the mapped columns only, so their size
  and their bounds are what they were (a `delta` row may again hold several frames'
  text, decision 99), and `frame` rows are left out of them. **Every read also returns
  the `seq` it looked up to** (the last row it passed, shown or not; the file's head
  when it reached the end), and the next read goes on from there: a stretch of `frame`
  rows gives a page with no rows and a position that moved, and is passed once. `head`
  may therefore announce rows the page does not draw. `raw` is
  asked for by a flag of the same read (one row by its `seq`, or a page), under the same
  authorization; its bytes then count toward the 4 MiB. The page offers it as "the
  harness's own frame" on a row, and shows it as text. `agent read` and the page use the same read. On another machine the read
  travels the fetch channel (N5).
- **The action record is not read this way while the generation may live** (runtime.md
  12.2): `recorded` is called for a generation known dead only.
- Live: the `head` notice tells the daemon the file grew; the daemon tells subscribed
  pages; the page reads after the last `seq` it has ([perf.md](perf.md) item 14).
- An approval's whole request is its `request` event, read by `seq`.
- **Size**: the machine page shows each file's size (with its `-wal`) and the total, and
  warns when the total is above 10 GiB. Nothing is deleted and nothing is synced. With
  `raw` the files are about twice what they were; streamed deltas add nothing (4.1,
  decision 99).

## 8. Idle reminders and quota, N2's part

### 8.1 Idle reminders

The table and its conditions are runtime.md section 6. N2 builds the timer:

- When a notice makes a row `idle`, the consumer sets that agent's deadline to the first
  threshold from `state_since`; when the first reminder is written, to the second.
- At the deadline the consumer runs X14 for that agent: one unit that reads the row, its
  tasks and its team again and writes the `reminder` row and its message, or nothing.
- After a daemon restart every row is `lost` until its `hello`, so `state_since` and the
  idle period begin again then. A reminder can come up to one threshold late after a
  restart, and never twice for one period.

### 8.2 Quota

- **Exhausted** (measured with a scripted 429: an `error` with
  `codexErrorInfo: usageLimitExceeded`, then the turn `failed`): the adapter reads
  `account/rateLimits/read` once and takes `until` from the window that is used up
  (`usedPercent` at 100; the later one if both), or none.
- **The order is `quota`, then the turn's end.** The sidecar writes and reports
  `quota {until?}` first and `turn_ended` after it: the row goes `working` to
  `waiting_quota`, and the turn's end then only raises its turn (runtime.md 12.3, S6). In
  the other order the row would be `idle` between the two for no reason. Nothing is
  handed by the row's state: what keeps a message out of an account that cannot run it
  is the next point.
- **The sidecar says it is not free while it knows the quota is used up** (4.4): its
  `take` carries `free: false`, so no message is handed and messages wait in the
  database. It holds none.
- **`hello` says it** (`quota {seq, until?}`, 3.3), because a `quota` notice below the
  position is not replayed and `hello`'s `state` has no word for it. At S1: when
  `quota.seq` is at or below the position (that notice was applied, and its message
  posted, before), the row is `waiting_quota` with that `until`, and nothing is posted.
  When it is above the position, the row takes `hello`'s state and the replay brings the
  `quota` notice next, which moves the row and posts X9's one message. So a daemon
  restart or a lost connection neither turns a waiting agent `idle` nor posts twice.
- A later `account/rateLimits/updated` that gives the time sends `quota` again: the row's
  `quota_until` is filled and nothing is posted (runtime.md 12.3).
- `machine_harness.quota` is `exhausted` while an agent of that harness on this machine is
  `waiting_quota`, written in the unit that moves a row into or out of that state.
- **Leaving `waiting_quota`** (the user's decision 89, the former OPEN 6: the agent
  leaves it by itself). **What says the quota is back** is one thing
  only: a read of `account/rateLimits/read` whose `ordinaryUsageAllowed` is `true`. The
  schema says of that field: null means unavailable, and a client must not infer
  recovery from percentages or reset times. So `false`, null and a read that fails all
  leave the agent waiting; a window below 100 and a reset time that has passed prove
  nothing. On `true` the sidecar reports `state idle` and sends `take`, and a waiting message is
  handed by the ordinary rule. workriver sends no prompt of its own, switches no model
  and starts no worker. The state stays what it is: it only keeps the row from being
  `idle`, and there is no other holding mechanism.
- **A stated limit: the message whose turn hit the limit is not sent again.** Its prompt
  was written and echoed (measured: the echo comes before the usage error), so its
  delivery is `effect`: the harness has it. It is in the session's
  history; the agent meets it at its next turn, which a waiting message or the idle
  reminder brings (8.1). Nothing sends it a second time: there is no resend
  ([delivery.md](delivery.md) section 11). Known, and not decided otherwise by decision 89.
- **When that read is made**: on an event where one can come.

  | The read is made | |
  |---|---|
  | At `until` | The harness's own stated time. It schedules the read and proves nothing |
  | When `account/rateLimits/updated` arrives | The push has no `ordinaryUsageAllowed`, so it only prompts the read. Measured in N2.0, signed in: none in 60 s of idleness before a live turn and none in 60 s after it, two during it. So an idle agent is not told by a push; whether one comes at a reset, or after use from another client, is not verified (5.1) |
  | When `more` arrives for an agent that waits | At most one read a minute |
  | Every 30 minutes, **only while something waits (a `more` came and the sidecar could take no message since) and no `until` is known** | No event can be counted on here. **[two-way]** |

  An agent that waits with nothing to deliver and no time known is not read at all:
  nothing waits for the answer, and the next `more` asks. **The core tells the adapter**
  of each `more` it reads while its quota mark is set (`Adapter::waits`, section 10), and
  of nothing else; the reads, and their timers, are the adapter's (N2.4, commits 3 and 5).
- Not verified: a real subscription running out. Only the scripted stream was used.

## 9. Recovery, N2's part

- The process side of runtime.md section 7 is 5.1: resume, else a new thread.
- **A generation above the first is told that it was restarted** (the user's decision
  90, the former OPEN 7): when X11 completes such a launch it posts one system message to
  that agent, in its place (a worker: its task's thread, or the intent's channel when it
  has no task; a teamlead: the intent's channel; a manager: the project's channel). It is
  an ordinary message, delivered as one (a system message: order number 1000, so it is
  handed before any message of an agent that waited), and is what makes the agent take
  its work up again. Two texts, by `resumed` of the launch (5.1), and both say what decision 94 did:

  | The launch | The message |
  |---|---|
  | The session was resumed | "You were restarted and your session was resumed. What you had left running was ended where workriver could find it: check before you rely on it, and start again what you need." |
  | A new session (the resume failed, or there was none) | "You were restarted with a new session: run `workriver brief`. What you had left running was ended where workriver could find it: check before you rely on it, and start again what you need." |

  The message does not say more than the sweep did: it may have left processes `alive`
  or `unverifiable`, and some are out of its reach (below), so a port or a file may
  still be held.

- A worker is not recovered by workriver (its teamlead resumes it): unchanged. Its
  resume is a generation above the first like any other: the sweep below and the message
  above are the same for it.
- **Processes the dead generation left are ended before the new one starts** (the user's
  decision 94, the former OPEN 9; the user's reason: the restarted agent is told so, and
  can start again what it needs). `dead` asks only that the sidecar and the harness are
  gone. A tool's process can outlive both (measured: a foreground tool process was alive
  2 s after its app-server was killed, in its own group), so a build, a script that edits
  files or a server on a port may still run in the worktree when the next generation
  resumes the session.
  - **Before every spawn of an agent, what its earlier generations left is swept** (the
    user's decision 144): one rule for a recovery, a worker's resume and the user's own
    start after a close; how the generation before ended, by a death or by a recorded
    close, makes no difference. When the new generation's row is claimed (it is
    `starting`), the consumer asks for that sweep (6.4: for every generation below the
    new one, its marker, the second marker of its session, and the sessions of its
    recorded command processes) and calls `spawn` when its `Swept` comes back. **A
    first generation has the same sweep**: it names nothing and ends at once, and with
    it the first spawn has the lock and the deadline as every other has. **The launch deadline is set at the
    claim** (2.7), so a sweep that never reports cannot leave the row `starting` for
    ever, nor a close accepted meanwhile (decision 86) unsettled. Until the spawn is
    made the generation is observed `NotStarted` (2.2, 2.6), so nothing claims the next
    one over it, and a consumer that started again asks for the same sweep. **A sidecar
    of the generation before that has said `stopped` and not yet exited holds the lock**:
    the sweep is put aside until it goes (6.0, B6) and is not counted as done. **A `Swept` for a generation the row has left, or whose
    launch has failed, starts nothing.** The sweep's own end is the forced end of a
    close.
  - It is the crash's sweep (6.4). **What neither a marker nor a recorded command's
    session finds is out of reach**, as 6.1 says of an earlier command's leftovers; the
    page's sentence for it is 6.3's.
  - What it could not end (`alive`, `unverifiable`) does not hold the spawn back: those
    are leftovers (6.3), the agent's line says how many, the restart message says that
    not everything could be ended (above), and the user closes them. **Nor does a sweep
    that had its right and could not look by everything** (`incomplete`: the evidence of
    an earlier generation is gone): it is not asked again, and the agent's line says
    "its earlier run's record could not be read: what it left could not all be looked
    for". **A sweep that `failed` is the other case and holds the spawn** (6.0, rule A
    item 4): it could not read the table, the boot or the fence, or write its record, so
    it has shown nothing; it is asked again after the pause, and the launch's deadline
    ends the waiting.
  - A daemon that stops after the claim and before the spawn finds the row `starting`
    with nothing spawned and claims the next generation (2.7). That one's sweep names
    the generation that never ran **and, behind it, the one that really died**: it
    names every generation below the new one (6.4). So decisions 94 and 144 hold in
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
    fn prompt(&mut self, action: &ActionId, text: &str, guide: Option<&Guide>, out: &mut Out);
    /// End what is under way in the running span, in the harness's own way. Called only
    /// for a harness turn the harness named (`span.harness_turn` is set), and it always
    /// writes.
    fn stop(&mut self, span: &Span, out: &mut Out);
    /// Asked before the core marks the answer: no write is "not written" (`cannot_read`),
    /// never marked. `request` names the request by `instance`; its `id` is the harness's
    /// own, what the reply is addressed with. An adapter writes nothing when a reply of
    /// that id cannot name one call (`Requests::reply`, 14.1.3).
    fn answer(&mut self, request: &HarnessRequest, payload: &Value, out: &mut Out);
    /// Ask the harness to exit in its own way (6.1 step 4): called by the core when it
    /// reads a close; its bytes go with the effect that ends the harness and the host
    /// writes them as "`leave`, bounded" says (14.1.3). Codex: nothing is written.
    fn leave(&mut self, out: &mut Out);
    /// Something waits for this agent and the quota keeps it back: called at each `more`
    /// the core reads while its quota mark is set (8.2). By default nothing.
    fn waits(&mut self, out: &mut Out);
    /// One line of the harness's output, as facts. The core keeps the line itself with
    /// the first row those facts give, unless that row is a `delta`, or with a `frame`
    /// row when they give none (4.1).
    fn read(&mut self, line: &[u8], out: &mut Out) -> Vec<Fact>;
    /// A timer the adapter asked for (the quota reads of 8.2).
    fn timer(&mut self, which: u32, out: &mut Out) -> Vec<Fact>;
    fn limits(&self) -> Limits;   // deduplicates prompts by id? a post's turn certain?
    /// The harness's own variable that names a session in what it runs, and the value
    /// for this session, of a generation that reported `version` (6.2). None for a harness
    /// that has none, or a version it was not shown on.
    fn second_marker(&self, version: Option<&str>, session: &str) -> Option<(String, String)>;
}
// The adapters' table: one adapter per harness name, made from the launch and the
// environment the host built once (5.1); and the same three arguments with no harness
// running, which the daemon's sweep and list ask (through `Runtime::second_marker`).
pub fn make(harness: &str, launch: &Launch, environment: &Environment) -> Result<Box<dyn Adapter>, String>;
pub fn second_marker(harness: &str, version: Option<&str>, session: &str) -> Option<(String, String)>;
pub enum Fact {
    Up { session, model, version, guide }, Failed { reason },
                                    // guide: the hash of the guide a new session was given
    TurnStarted { turn }, TurnEnded { turn, how, usage, diff },
    Echo { action, turn },          // the harness confirms a prompt, in any of its ways
    Refused { action, error },
    Interrupted { turn }, NothingToInterrupt { turn },
    ModelOutput { turn },           // the model began an item of output in that turn
    Request { instance, id, turn, kind, holds, expires, .. },
                                    // instance: the adapter's number of it, 1, 2, ...;
                                    // holds: false for an offer nobody waits on;
                                    // expires: its time limit, if any (4.5)
    Resolved { instance },          // the request: the harness says it is over (5.5)
    AnswerRefused { instance },     // the answer written to it: refused outright
    Output(Event), Quota { until }, QuotaBack, Notice { text, level, show }, Compacted,
}
```

What the core already does because Claude needs it (N0), so that N3 adds an adapter and
nothing else:

| Claude, measured in N0 | Already in the core |
|---|---|
| An approval arrives after `result`; a turn starts with no prompt; an empty result comes while input closes | Turns are spans (4.5); several requests open at once; a harness turn that ends with nothing in it changes nothing |
| An interrupt's receipt succeeds though the turn had finished | A stop's outcome is "the interrupt was issued"; whether it stopped the turn is the span's end (`stopped_by`) |
| A span can hold only open requests, with no harness turn (the approval after `result`) | A stop is the adapter's to carry out (4.5): the core never assumes a harness turn to interrupt. For Claude: refuse the open requests |
| Options a person reads | A known option travels as its id and the page writes the text (3.3); the adapter makes no text of the interface |
| A single classifier refusal has no request; the third in a row is one | `notice` with `show`: S8 and X9's message. A request is a request, whatever its reason (`why_kind`) |
| Tool children are not in `claude`'s group; MCP servers are | The close is the snapshot (parent, session, the two markers), then the normal exit, the group, and what is tied (6.1). Which of the ties holds a harness's processes is each adapter's to measure: for Codex the tool shell is tied by its parent alone |
| The model asks the user a question (`AskUserQuestion`) | A request of kind `question` with the flat `form` of 5.5; the card is the same |
| A single classifier refusal has no request (above) | If Claude offers a way to allow one retry, it is a request that holds nothing, with a time limit, as Codex's `denied` (4.5, 5.5); if not, the `notice` stands. **The probe ahead of N3 found none in the two places it looked** (the CLI's help and the handshake's capabilities; an API key, 2.1.336; 10.1, row 9) |
| The user's login-shell PATH decides whether hooks and MCP servers work | 2.1, 2.4. The probe ahead of N3 saw four hooks find an executable on the login shell's PATH (10.1, row 11); its MCP servers were started by an absolute path, so it shows nothing of the PATH for them |
| Resume is an argument (`--resume`) | `command` sees `launch.resume` |
| The handshake cannot show that approvals, stop or resume work | Nothing is refused at the handshake; the behaviour test is N3's |
| `rate_limit_event` | `Quota`, `QuotaBack` |
| A sub-agent's frames carry `agent_id` | `source` on any event |

N3 must show the four answers of 5.6 for Claude. `Limits` is where "deduplicates by id"
would let the core issue a `possibly_issued` prompt again; with no sidecar restart no path
of N2 uses it, and it stays false for Codex. The probe ahead of N3 measured a completed
input only (10.1, row 1), which is not the case this is for: Claude's answer is N3's.

**What N3's design must answer, with no change to the core or the frames.** Where the
probe ahead of N3 measured something of a question, the row says so and 10.1 has it.
**Every row is open**, and 10.1's list adds to them.

| Question | Why |
|---|---|
| Claude's interrupt names no turn. When the sidecar's view lags, it can hit the next turn Claude started by itself. What is reported then? **Measured (10.1, row 4): four interrupts had a receipt; no field naming a turn was found at the top level of three requests, and the top-level fields of the main `result` whose name holds "turn" were counts. The fields were picked by name. Open** | `stopped_by` and the stop's delivery must not claim a turn the stop did not end |
| A new Claude session's id may not be known before its first turn. How is `session` given at "up"? (Claude takes a `--session-id` of the caller's choosing.) **Measured (10.1, row 7): in two starts left 2 s without an input, the id the caller chose was in no frame. Open, with what shows that a resume took** | X11 completes a launch on the first `state` with the session; "up" must not have to wait for a turn |
| What completes an answer's exchange, what says that a request is over, and what refuses an answer's write (5.5, for Claude). **Measured (10.1, row 5): a tool result that names the tool use came for a command that was not allowed; a cancellation carried the request's id. Open** | The same rule: the harness's own word that the request is over, and nothing concluded about what it did with an answer (decision 169) |
| How the guide reaches a resumed session (5.1's table, for Claude). **Measured (10.1, row 8): in three resumes the answers did not follow a guide given with the resume. Open** | A resumed session may hold an old guide |
| What says the quota is back (8.2). **Not tested** (10.1) | `hello.quota` and `take.free` are the core's; the fact is the adapter's |
| What names Claude's turn, so that a stop can be carried out (4.5)? Can Claude end a span that holds requests only, with no turn of its own running? | `take.turn` is the core's, from the fact "the harness's turn, by its id", which is the adapter's. Until the adapter gives it a stop waits. If Claude can end a span with no turn of its own, the adapter says so by one more fact; nothing of N2 needs it. **Measured (10.1, row 4): no field naming a turn at the top level of three requests; the main `result`'s top-level fields whose name holds "turn" were counts; the fields were picked by name, and nothing else was looked at. Open** |
| Does Claude put a variable that names the session into what it runs (6.2)? **Measured (10.1, row 6): `CLAUDE_CODE_SESSION_ID` on the processes looked at; two names for a turn absent. Open** | `second_marker`: the sweeps take whatever the adapter names, or none |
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
| 1 | **An input that had completed, sent again with the same UUID, was echoed and its effect was not repeated.** Three sequences A, B, A in one process (A and B the same text, two UUIDs; the effect a byte appended to a file): the file held 1, 2, 2 bytes each time. The repeated A was echoed, with no assistant frame and no `result` in the 15 s watched. Once more after a resume in a new process: A again left 2; a new UUID made 3 | Exactly-once through a failure. A repeat of an input that had **not** completed (cut before its echo, or during its turn) was never sent | [delivery.md](delivery.md) B4 and 5.3 here: a delivery has at most one attempt that may have reached the harness, and a `possibly_issued` prompt is never written again; B4's accepted gap stands (decision 123: a loss of power can lose the mark, and then one message that was written is written a second time). The three sequences are evidence for an input that had completed, and for no other |
| 2 | **In the crash windows sampled, the write left no row and the echo did.** The CLI was killed at three points, six times each, and the session's own file read for the input's UUID: before the write 0 of 6 (an unsent UUID, the control); right after the write was flushed 0 of 6; right after the matching echo was read 6 of 6 | That the turn ran, that a tool had its effect or that an answer was taken: the echo shows a user row and no more. Other moments than these three | 4.2: the mark is durable before the first byte, and a write without its confirmation is `possibly_issued`, which ends `unknown`. Which frame is Claude's echo is N3's to state ([delivery.md](delivery.md) section 5, the table per harness) |
| 3 | **A resumed process, left idle, said nothing of the past.** After each of those 18 kills a new process resumed the session and was watched for 1 s with no input: only the handshake's answer came, never the input's UUID. Three more kills with a permission request pending: the resumed process did not ask again in the 3 s watched, and the command's file was not made | Anything beyond the resumed process's own output in those 1 s and 3 s. What the model does with the history once it is given an input | 5.6 as it stands: no sidecar reads history to settle anything; an `unknown` of a dead generation stays `unknown`, and every other delivery of it is settled from the dead generation's own file ([delivery.md](delivery.md) 5.2: no mark, a message goes back to `waiting`, an answer or a stop is `moot`). The measurement changes none of it |
| 4 | **An interrupt had a receipt. No turn was found in the places looked at.** Six trials in which a sub-agent in the background asked for a permission **after** the main `result`, each such request with its agent id. Four had an interrupt, each with a matching receipt: two before the next input, two after the next input had been written (in the stricter one that input's echo had not come in 5 s). **In all four the driver also denied the pending request**, and the file was absent. The two controls without an interrupt: a denial alone, no file; an approval of the exact command alone, the file. Three requests were read field by field: none had a field naming a turn at its top level, and the main `result`'s fields with "turn" in their name were counts | **That an interrupt stopped anything**: with the denial in every one of the four, the absent file is the denial's effect as much as the interrupt's. Which turn an interrupt ended. That the next turn had begun because its input was written. A turn in the receipt's other fields, in a request below its top level, or in any other frame: not looked at | Section 10's first table, second row: a stop's outcome is "the interrupt was issued", and whether it stopped the turn is the span's end. What names Claude's turn is a question below |
| 5 | **Neither the write of an answer nor a tool result that names the tool use showed that the answer had its effect.** Two races of "allow" against an interrupt, one in each order: both times the tool result for that tool use came with an error and no file was made; only with the interrupt first did a cancellation come that carried the request's id. Two commands asked for in parallel (1 run): one request came within the 5 s it was held, the second only after the first was approved; the two request ids differed; **both tool-use ids appeared in tool results, and only the first command's file was made**; the second was absent after an interrupt and then a denial. A question of the model (`AskUserQuestion`): answered, the answer was in the final text (1); interrupted unanswered, a cancellation frame and an error result (1) | Two requests held open at once. More than one run of each condition. That a tool-use id is the request's id, or evidence for it: the two are different ids, and a result naming the tool use came for the command that was never allowed | 5.5: nothing is concluded about an answer from a tool result or from the order of frames (decision 169). What says that a request is over, for Claude, is a question below |
| 6 | **The processes looked at carried `CLAUDE_CODE_SESSION_ID`, the session's id; two names for a turn were absent.** Four tool processes (two in the foreground, two detached in the turn before): all four had it equal to the session; `CLAUDE_CODE_TURN_ID` and `CLAUDE_TURN_ID` were in none. A child detached in one turn wrote 0.97 s before the next turn's tool did, with the same value. Every MCP server instrumented had it too, and no `CLAUDE_SESSION_ID` | A sweep by it: no process was looked for system-wide. A carrier of the turn under any other name. Which start of a session a process is of | 6.2: a second marker is the adapter's to name, is an extra clue, does not tell one start from the next, is used only with the lock held and the fence unchanged, and the same session opened outside workriver gives the same value. 5.7: with no certain carrier of the turn, `author_turn` stays empty and `posts` is `unknown` |
| 7 | **In two starts the session id the caller chose was in no frame before the first input.** Both were left idle 2 s. In one traced start the first frame that held the id after an input was `command_lifecycle` | A longer wait. Whether `system/init` comes before the first input: the probe looked for the id, not for that frame. **That the CLI took the id asked for in general, or what it does with one it cannot take: no control with an invalid id or an invalid resume was run** | None gives a consequence. "The session at "up"", below |
| 8 | **In three resumes a guide given with the resume did not change the answers.** Two resumes with another guide in `--append-system-prompt`: the old conversation's word (VIOLET) came back and the new guide's word (RIVER) did not. One controlled sequence of three launches: the first, with the original guide, answered AMBER and VIOLET; its resume with the new guide answered AMBER and VIOLET again; a new session with the new guide and the same question answered RIVER, without VIOLET | What instructions the model was given at the resume: only answers were read. Whether the argument was dropped or was taken and outweighed. A resume with no such argument. Any other source of instructions | 5.1 records the same of Codex and has a rule for it; whether it is Claude's is a question. "The guide at a resume", below |
| 9 | **Six denials were six notices; two of them stated the classifier as the reason.** `auto` mode, a rule of the probe's that denies one file. Three sequences of two attempts, each a new input: six `permission_denied` notices, no request, no file. The two notices of the last sequence stated the classifier as the reason; for the other four no reason is reported. Neither the installed CLI's help nor the capabilities read at the handshake named an operation that allows one denied action | A third denial in a row. A subscription login: its classifier, its modes and its rate-limit events may differ. An operation that is not in those two places | Section 10's first table: "if not, the `notice` stands" |
| 10 | **A closed input alone ended the CLI, with status 0, seven times.** Idle: 0.018 and 0.129 s. While a short command ran: 3.67, 3.76 and 3.93 s, and each command had finished its last write. With a permission request pending: 2.61 and 3.64 s, and the command's file was not made. Before the close the CLI's tree had 1, 4 and 1 processes; none of those lived after the exit | A deadline. A long command. **Anything of a signal in a close**: only the closed input was tried. Every descendant: no leftover was looked for | 6.1 steps 4 and 5 as they stand: the harness is asked to exit in its adapter's way and its input is closed; "at the leader's exit, or 1 s after the input was closed, TERM; 2 s after that, KILL". Five of the seven exits came later than 1 s. What a TERM in that second does to the CLI was not measured |
| 11 | **Four local starts: the MCP server's helper was not in the argument list the probe built for its wrapper; four hooks found the login PATH's executable; four MCP servers were initialized; one was called.** A login profile that prints a greeting and adds a directory: four `SessionStart` hooks found the executable there and wrote their file. Four MCP servers configured in the project's file, each by an interpreter's and a script's absolute path, got `initialize` and `tools/list`. Two of the four starts were with the key that failed at the model and a third had a permission request left unanswered: **only the fourth completed a `tools/call`**, after its permission was answered | The arguments of the CLI itself, after the wrapper: they were not read. That the PATH decides whether an MCP server starts: these were started by absolute paths. Other shells. A user-level or managed configuration. More than one call | 2.1 and 2.4 (the PATH taken from the login shell, a greeting kept out of it); the `Adapter` trait's "no MCP configuration in the arguments" |

#### The session at "up"

What the design says now, and it stands: X11 completes a launch on the first report that
the harness is up, "with its session, model and version" (runtime.md 12.1; 2.3 here), and
`agent.session` is "the harness's own session id" (data.md). runtime.md 8 lists the session among
what the handshake can check, in `system/init`, and its command names no `--session-id`.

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
writes, the `prompt` row carries the hash, and only that action's confirmation makes the
hash the session's recorded guide.

What row 8 adds: in three resumes of Claude the answers did not follow the guide given
with the resume. It does not say what the resumed session holds. Whether Claude's
adapter takes 5.1's third row is N3's to decide (the fifth question below).

Two things an existing rule gives, if it does:

- **Which message carries the guide is the existing order's to say**, and nothing new:
  the next message handed, by [delivery.md](delivery.md) B6. The restart message of
  section 9 is a level-1 message with the arrival number of the moment it is written,
  and "level-1 messages that waited earlier are handed before it" (delivery.md section
  7). The order is the level first, then the arrival number: a level-1 message that
  waited before the restart goes before it; a message of level 2 to 4 goes after it,
  however long it waited. **The guide goes with the message that is in fact handed
  first**, whichever that is.
- **The recorded hash says which guide's delivery was last confirmed** (5.1: "only
  confirmation of that action"). It does not say what the model is given at a later
  resume, whether an older instruction is still in force, or which of two the model
  follows.

#### Not tested

- **A quota's reset**: nothing was run to exhaustion. 8.2's question (what says the quota
  is back) is as open as before.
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

1. **What names Claude's turn**, when none was found in the places looked at (row 4)?
   The same question for every fact that carries a turn, not only for a stop:
   - `Echo { action, turn }`: the span a message's echo is in (4.5: "a confirmation
     binds the delivery to the span of the harness turn it names");
   - `Request { id, turn, .. }`: the span of a request that comes after a `result`, or
     from a sub-agent (row 4);
   - `TurnStarted` and `TurnEnded { turn, .. }`: where a span ends, and so where `used`
     and a stop's evidence are looked for.
   [delivery.md](delivery.md) section 5 leaves the echo, the first output and a refused
   prompt to N3, and section 8 leaves to it how Claude is given an input during a turn.
2. **A stop** (4.5: handed only for a harness turn the harness has named). What is
   reported when an interrupt written for one turn meets the next? **A span that holds
   requests only**: section 10's first table says "for Claude: refuse the open
   requests", 4.5 says a stop of such a span waits and that no adapter of N2 can end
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
   (section 9), which by then either still waits or has been handed: how does each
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
8. **The second marker.** Is `CLAUDE_CODE_SESSION_ID` Claude's (6.2), and is it among the
   harness's per-session variables that 2.4 removes? Row 6 shows it on fixture processes
   and shows no sweep.
9. **Deduplication** (5.6's second answer, `Limits`): row 1 is a completed input only.
10. **The classifier.** Whether a single denial can be allowed one retry is unknown:
    none was found in two places, under an API key (row 9). Apart from that, N0's
    request at the third denial is to be seen again on the present version and login.
11. **A post's turn**: is there a carrier other than the two variable names looked for
    (row 6)?

## 11. The one-way doors of N2

| # | The door | Why it is one |
|---|---|---|
| D1 | One sidecar process per generation; a dead sidecar is a dead generation; no reattaching to a harness (section 1) | The action rule's "older mark" branch, `turn_ended` `unknown` and every recovery path are built on it. Reattaching later would need a harness that survives its pipes and a new meaning for a mark found at start |
| D2 | The protocol's version rule and version 1's frames (3.2–3.4), with the spelling of `how` and of a request's `what` (3.3, 3.4); where a sidecar connects and how it proves itself: `GET /api/sidecar` on the daemon's local listener, `Authorization: Bearer <sidecar token>` (3.1) | A sidecar outlives its daemon's upgrade: a daemon must speak, or refuse by a rule the old sidecar already knows, every version still running, at the address the old sidecar already has |
| D3 | The instance directory's lock and `harness.json` are what `dead` is (2.6) | A later version that observed otherwise would call a living old sidecar dead and start a second harness on the same session |
| D4 | The file: `output.sqlite`'s two tables, `format`, **`event.raw` holding each frame of the harness as received, a streamed delta's excepted**, and the event kinds with the bodies 4.3 lists, the first `state` after "up" with its session, model and version, and a `tool` row's `pid`, `start`, `sid`, among them (4.1, 4.3) | Nothing is deleted, so every later version reads every earlier file |
| D5 | The action id's text (3.4); and `launch:<agent id>/<generation>` in `machine.sqlite` (6.4) | It is in files and in the daemon's parsing of them |
| D6 | A turn is the sidecar's span of activity (4.5) | `agent.turn`, `delivery.turn` and a stop's target are stored and synced |
| D7 | A request's id is its event's `seq`. Its known option ids are `accept`, `accept_session`, `decline`, `cancel`, `amend_exec_policy`, `amend_network`, `grant_turn`, `grant_session`, `deny`, `approve_retry`; an option with no id of ours is `other:<n>` (5.5) | `approval.request` is stored and synced. The option ids are in stored requests, notices and answers. The page uses them for its labels |
| D8 | The marker's form and its tag (6.2) | Processes carry it across upgrades |
| D9 | `seq` is the order of what a sidecar reports, and the daemon applies by position; a sidecar reports only its own generation's rows (3.5) | The file's order becomes the order of record; a second source of notices could not be added beside it |
| D10 | What a version-1 sidecar does with what it does not know (3.2's table): `hello.carries` and that an unknown request is reported "not written: cannot read"; `refused` is followed by its `then`, which is `close` when absent or unknown, and the three values of `then`. (Two sentences that stood here went with the held prompt, section 15: "a refused sidecar writes no held prompt" and the outcome `withdrawn`) | It is the behaviour of a binary that is already running when the first later version arrives. Whatever is not said now, that binary does for ever |
| D11 | The names that are read across versions (below) | The reader and the writer are binaries of different versions |

**Names, one by one.** One-way, because a later version reads what an earlier one wrote
or the reverse:

| Name | Read across versions by |
|---|---|
| `<data>/lock` | An old daemon and a new one must contend for the same lock |
| `<data>/agents/<agent id>/lock` | A new daemon observes an old sidecar (D3) |
| `harness.json`: its name and its fields `generation`, `pid`, `start`, `pgid`, `sid` | The same (D3) |
| `launch.json` and its `port` field | A later daemon reads the port for the machine page (2.2) |
| `output.sqlite` | D4 |
| `machine.sqlite` | A later daemon reads a sweep's recorded action and outcome (4.1, 6.4) |
| `WORKRIVER_AGENT` | The process list of a new daemon reads the marker of old processes (D8) |
| `/api/sidecar`, the local listener, the Bearer token | An old sidecar connects again (D2) |
| `WORKRIVER_TOKEN`, `WORKRIVER_HOME`, `WORKRIVER_PORT` | A new command line, in the shell of an agent started before the upgrade |

Two-way: every bound and deadline; the remaining fields of `launch.json` (one binary
writes it and reads it at one spawn); the names `WORKRIVER_SIDECAR_TOKEN` and
`WORKRIVER_AGENT_TOKEN` (the same); `sidecar.log`; the local table of the position; the
adapter interface; which Codex settings a mode maps to; which `then` a daemon sends.

**What slice N2.0's measurements and decision 88 change of these: no door.**

| Changed in the text | Against the doors |
|---|---|
| A close's snapshot also takes the harness's tree by parent (6.1) | The outcome's three lists and their names stand (what falls into which is the next table's, after decision 93). `harness.json` and the `launch` event keep their fields (D3, D4) |
| The daemon ends a recorded harness whose sidecar is gone (6.5) | D3 stands: `dead` is still the lock and `harness.json`. Only what the daemon does while the answer is `NotKnown` changed |
| An answer's outcome and its request's end (5.5; decision 169) | The write done, for a reply; else the adapter's two words (`Resolved`, `AnswerRefused`). The frames, the record and the option ids stand (D2, D7). Of `how`'s spelling one value is no longer written, `{"in_doubt":"no_echo"}`: nothing but tests ever sent it |
| A model's question as a request of kind `question` with a `form` (5.5; decision 91) | Additive by 3.2: a new value of `kind`; `form` is in the frames, the `request` event and `approval.shape` already. No option id is added (D7) |
| The marker forwarded to stdio MCP servers (6.2) | D8 stands: the same marker |
| The other kinds of server request are refused; an MCP form with a decline (5.5) | The adapter's. Nothing stored |

**What decisions 89 to 100, the two probes and the check of slice N2.1 change of these:
no door that stood is changed; three lists grow, before any version has shipped.**

| Changed in the text | Against the doors |
|---|---|
| A refused sidecar writes no held prompt under `stay` too (3.2) | D10, as it stood then. Gone with the held prompt (section 15) |
| The spelling of `how` and `what`; `posts` `unknown`; `withdrawn` in the record (3.3, 3.4, 4.2) | D2, D10: written down from N2.1's fixtures and code. Nothing built changes |
| The bodies of 4.3 as the file has them | D4: written down from N2.1's code. Nothing built changes |
| A file of unknown format: exit 74, no `stopped` (4.1) | Not a door: the status is two-way. The text's two sentences could not both hold |
| A `denied` card: one more `kind`, one more option id `approve_retry`, a request that holds nothing (4.5, 5.5) | Additive by 3.2: `kind` is open; D7's list of ids grows by one, and no id that stood changes. **No frame, no row of the file, no step of the record.** The core's part (a request that holds nothing) is new code in N2.4's first step; D6 stands, since no such request existed |
| An option with no id of ours is `other:<n>` (5.5) | D7: written down from N2.1's fixture |
| A close ends what is tied by parent or session (6.1) | The outcome's three lists and their names stand. Which list a process falls into changed, before any close was built (N2.3) |
| The second marker (6.2) | D8 stands: workriver's marker is what it was. The second is read, never written by us, and is not a name of ours |
| A `tool` row's `pid?`, `start?`, `sid?` (4.3; decision 97) | **D4 grows: three optional fields of the version-1 file, so they go into N2.1 now.** No frame, no table, no column and no step of the record changes; a reader that does not know them ignores them |
| `event.raw` and the kind `frame` (4.1, 4.3; decision 98) | **D4 grows: one column of `event` and one event kind, in the version-1 file, so they go into N2.1 now.** `format` stays 1: no file of it exists outside tests. No frame of the protocol and no step of the record changes; the reader gains a flag |
| A streamed delta keeps no `raw` (4.1; decision 99) | D4, before any file exists: which rows have a `raw` is narrower by the `delta` rows. No column, kind or body changes. Turning it on later would only start writing a value; no file needs converting either way |
| A `denied` card ends at its time limit (4.5, 5.5; decision 100) | **No frame, no outcome, no reason code, no option id.** The request settles `withdrawn`, which stood (D2's `pending_settled`). D4 grows by one optional field of the `request` body, `expires`, written from N2.4 on. The limit and the timer are the sidecar's; the daemon gets nothing new |
| A read returns the `seq` it looked up to (section 7) | Not a door: the reader's interface, inside one binary |
| The sweep before a recovery (6.4, section 9) | D5 grows by one id form, in `machine.sqlite` only. The trait's `sweep` and `Swept` are used as they are |
| The restart message; leaving `waiting_quota`; the force-end's one end | Nothing stored changes |

**For slice N2.1, which was built from the text as it was before N2.0: no frame of the
protocol, no step of the record and no option id it built changes, and nothing that was
in the file is taken out or renamed. Two things are added to the file it writes, both by
the user's decisions and both before any version has shipped: the three optional fields
of a `tool` row (decision 97), with the read of a process's start time and session when
such a row is written; and the column `event.raw` with the kind `frame` (decision 98),
with the reader's flag. A `delta` row keeps no `raw` (decision 99): the one place that
says which kinds keep it now says "all but `delta`", an adapter may join delta frames
into one row as before decision 98, and the byte-for-byte test expects a delta line in
no `raw`. `start` and `sid` are written only for a process under the harness (4.3).**
Three more things touch its code, none of them a door: the fix round of its check (what a
version-1 sidecar does with a `refused` it cannot read whole, with a close it cannot
read, and with a form's answer to a request that is over; reading the format before
writing); and, as N2.4's first step, the core giving up its own inference about an
answer and learning a request that holds nothing, with its time limit (14.1). The file and its event kinds,
the record and its steps, the queue, the protocol's types and the fixtures were then as
they had been. **What decisions 102 to 115 change of them is section 15**, and it does
change built things. The snapshot and the signals of a close are N2.3's, the observation and 6.5 are
N2.2's and N2.3's, and everything of 5.5 is N2.4's. Two things N2.1 was not to close, and
did not (its check): `kind` in `pending_added` and in the `request` event takes values the
core does not know (`question` and `denied` are the first), and `form` and the answer to
one are JSON the core and the frames carry whole and do not read.

## 12. What this adds to the N1 seam, and the place for N1's list

Additive only:

| Where | Added |
|---|---|
| `Hello` | `protocol`, `harness`, `pending`, `head` (runtime.md 12.8 lists them; the build left them out); `quota` |
| `Notice` | `seq` on each; `PendingAdded`, `PendingSettled`, `Notice`, `Compacted`, `Head`; `again` on `Outcome` |
| `How` | Two values. `refused`: the harness refused it outright. ("Not written: not supported" is removed with decision 122: N2.1's `How::not_supported` goes, and `hello` gains `carries`.) "Not written: withdrawn": in the record only, never in a notice (3.3); `recorded` can return it for a request the daemon itself had ended, and the daemon's mapping must know it (the receipt is already final; nothing changes) |
| `Publish` | `EventsAfter(seq)`; `then` on the refusal; `More` |
| `Notice` | `Take`, `Used`; `Busy` is gone (section 15) |
| S1 | With `hello.quota` whose `seq` is at or below the position: the row is `waiting_quota` (8.2). Nothing else of S1 changes |
| What the runtime sends into the one queue | Beside a child's exit and a sweep's end: "look at this agent again" (2.6), for whichever of its reasons: the instance lock came free, its repeat while a recorded harness still runs, a `harness.json` with no process reached 5 s |
| The consumer | The position read at S1 and written with each notice's last unit; the launch timer it asks the shell for when it first meets a generation `starting`, with the time the runtime recorded (2.7), and at that timer `Runtime::kill`; an observation at each look the runtime sends, and no timer of its own after `NotKnown` (2.6); the reminder deadlines |
| The trait | Methods added: `kill(agent, generation)` (12.1 below); `processes`, the one read of the machine's processes behind 6.3's list (14.1.2); and `second_marker(harness, session)`, the adapters' table the runtime is made with, by which `Agents::processes()` asks for the second markers of its agents (6.2). `SweepTarget` gains `Before`, `Observed` gains `NotStarted` (2.6), a sweep's entry is the list's entry whole (6.3), and an outcome gains `incomplete` and `superseded` (6.0). `Runtime::deadline(agent, generation)`: the launch's recorded time (2.7). `kill` also lets go the lock the runtime keeps for that generation's spawn. The other signatures are as built, and runtime.md 12.8 shows them. The real `observe` may signal the recorded harness during one handling without waiting for its exit (6.5, section 13). A marker sweep of a dead generation is the started one of runtime.md 12.8 (`sweep` with `Marker`, `Swept` back), not a call that returns the outcome; **a sweep that was started always ends in one `Swept`, its failure included** (12.2 below) |
| Every spawn (X10, a worker's resume, the user's start, a first start) | It waits for the `Swept` of the sweep before a recovery (section 9; decisions 94, 144); a `Swept` for a generation the row has left, or whose launch failed, starts none |
| A `denied` card's time limit (decision 100) | Nothing: S4 and X19 settle it on `pending_settled` `withdrawn` as they settle any request the harness withdrew |
| X11 | The restart message when it completes a launch of a generation above the first (section 9; decision 90) |
| data.md 6.3 | The local table `agent_position` |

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
| 1 | The consumer cannot end its own child at the launch deadline: it holds a number, and `Runtime` has no such method | **Written here** | `Runtime::kill(agent, generation)`: KILL through the handle of the sidecar child the runtime holds for that generation; it returns without waiting, the exit comes as `ChildExited`, and a runtime that holds no such child does nothing. Named by agent and generation, not by the child's number: after a consumer's panic the new consumer holds no number while the runtime still holds the handle (2.7), and after a daemon restart the same call does nothing, which is decision 88 |
| 2 | `Observed` cannot tell the consumer which of 2.6's waits applies; one 30 s deadline served every `NotKnown` | **Written here** | The trait and `Observed` stay. Whatever answered `NotKnown` owes the next look (2.6): the real runtime sends "look at this agent again" into the queue. The consumer sets no timer after `NotKnown`; its 30 s timer stays for a step of its own that did not complete (a unit that failed, an entry that waits for a stream) |
| 3 | After a consumer's panic the exit of a child spawned before it is ignored | **Applied** | Built: the exit of a child the consumer does not hold is an observation when the generation is the row's, its close is not accounted for and no sidecar is bound |
| 4 | A delivery handed to a generation that dies has no place to be ended from; chat has no read for it | **Obsolete** | The receipts in chat it speaks of are gone. A delivery is a row of `delivery`, and what was handed to a dead generation is settled from its file by the delivery module before the next generation is claimed ([delivery.md](delivery.md) 5.2, rows 17 and 17a; 4.2 here), on the keeper's side whichever it is |
| 5 | The sweep before a recovery has no shape in the seam: no target, and `Swept` names an agent only in a field called `close` | **Part obsolete, part written here** | Obsolete: a `Swept` can no longer be taken for a close's, since a sweep's end acts only through the close its action id names, still handed to that generation ([delivery.md](delivery.md) B3). Written: the field is `of`, "the agent and generation it was for"; the target `Before {agent, generation}` (the generation being started; 6.4 says how far back it goes) and the spawn that waits for its `Swept` are N2.3's (section 9) |
| 6 | A dead generation's close joined the sweep's three lists to the ones its sidecar had recorded, so one process could be both alive and ended | **Obsolete** | Nothing is joined now. A `closed` the dead sidecar wrote is applied from its file as its notice, and that accounts for the close; a sweep's end that then finds no close handed changes nothing. With no `closed` in the file there are no recorded lists, and the row's outcome is the sweep's alone |
| 7 | The stand-in wrote a held prompt only after the new connection's first `owed`; the core wrote it with no connection | **Obsolete** | No prompt is held (section 15), and there is no stand-in |

The same check listed nine small differences. **Applied**: the pause and the timer's length
are the shell's settings; one "rows changed" waits at most, a pass-again joins it. **Written
here**: `Launch` gains `harness_path`, read from `machine_harness.path` in the unit that
issues the tokens (the runtime reads no store); the launch timer is a kind of its own, so
no timer needs to carry a time (2.7); runtime.md 12.8's sketch now follows the build;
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
| **The death's record on the sidecar's own live `stopped`.** "Its file is owed a read to its end" was written on two of the three paths that write `stopped` | **Applied in the build**: one function records a death, on every path, the live `stopped` among them (runtime.md 12.4) | — |
| **A `starting` generation with no close, observed dead, whose file's read answers "not yet".** Nothing observed it again | **Applied in the build**: the death is recorded from any state, so the file is owed its read and the pass reads on when the store changes; the consumer's own timer brings the observation that then claims the launch again. N2.2 owes the test with real files (14.1.1, K4) | — |
| **A stop given while a prompt is written and the harness has not answered it.** As merged: read at once, nothing written, the span ended, the stop `moot`, `turn_ended`. As this file first read it: carried out with nothing written, the stop `effect` | **Neither: a stop is handed only when it can be carried out** (the user's decision 137; 4.5). In that window the harness has most likely received the prompt and runs it, so "the turn has ended" and "the stop took effect" were both false. `take.turn` is stated only once the harness has named its turn; before that the stop waits at the keeper, and the harness's answer makes the sidecar take again. A stop settles no prompt, so decision 87's list loses "the user's stop" (4.4). `already_ended` keeps its one meaning (the turn named is not the running span); what is left of "nothing to interrupt" for a stop that was handed is "not written: nothing to stop" (4.4's table) | [delivery.md](delivery.md) B5: an attempt is made only when the object's condition, stated by whoever can touch it, makes it meaningful. Both earlier answers made the attempt first and then gave a name to its having done nothing |
| **The thread of the consumer ends** outside what catches a consumer's panic (a panic in the runtime's `hang_up_all`, or in the loop itself) | `node` learns of it (the thread's end) and its `run` returns that error to its caller. **What the daemon's process then does is not decided in this slice**: nothing but tests calls `node` yet. Recommended for the slice that builds the process: it exits with a status of its own, and its sidecars go on and connect to the next daemon (2.5) | runtime.md 12.7 covers a consumer's panic only. A daemon with no consumer applies nothing and hands nothing, and "a daemon restart stops no agent" makes its exit harmless. The user sees it, so it is the user's to confirm |

Points left to N2 by reviews and notes, and where each is answered:

| Point | Answer |
|---|---|
| A superseded connection of the same generation and its queued notice | 3.6 |
| A bound on `spawn`, `observe`, `recorded`; concurrency of the runtime's calls | None waits: 2.2, 2.6, 4.2. A slow spawn is handed to a thread (runtime.md 12.1) |
| A launch taken as final too early; tokens issued again beside a living sidecar | Observe first (12.2); the lock taken before anything (2.3); a refused sidecar with no harness exits (2.5) |
| A `lost` row is never looked at again | 2.6: the child's exit, or the lock's event |
| The speculative `working` mark, the `heard` counter, `ASK_AGAIN` | Gone with the subscription; the position replaces `heard` |
| A hung launch before the first `hello`; death with a hung lock | 2.7, 2.6 |
| How soon a sidecar frees its lock after its harness died | 2.8: when its report is written, and no later than the forced end of a close |
| A stop that arrives when a close has arrived for its agent | `moot`, `agent_closed`, at arrival ([delivery.md](delivery.md) section 4.1) |
| No `ended` inferred from a `hello` | 3.5: replay |
| The action id's text | 3.4 |
| The write buffer admits the largest `owed` | 3.1 |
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
| `host/mod.rs` (a Unix socket the service calls into, prompt and answer as calls with replies), `host/peer.rs`, `service.rs`, `side.rs` | **Go**: the sidecar connects and subscribes |
| `journal.rs`, `journal/` | **Go** (the JSONL journal); the reader's bounded paging is the idea kept in section 7 |
| `server/hosted/` (`mod.rs`, `lifecycle.rs`) | **Go**: `agents` is the owner |

**Differences from runtime.md**, including decision 88's exception in section 12:

| runtime.md | Said | Now |
|---|---|---|
| §2 | Reads `read`, `request`, and `events {after}` as a read | No read messages: the daemon reads the file. `events {after}` is the replay's start, and nothing is answered |
| §2, §12.7 | "N2 says whether a sidecar can come back to a living harness" | It cannot (D1) |
| §3 | The instance directory holds "the bodies of large approval requests" | They are `request` events of the file |
| §3 | `action(id, kind, state, outcome, at)` | Also `generation`, `target`, `seq`; `meta`; `event.seq` autoincrement; `event.raw` (decision 98) |
| §5 | The marker's tag | The data directory's own, random, kept in `<data>/tag` (6.2); the parent relation and the session as ties at a close (6.1) |
| §5 | "Ending leftover processes is the user's alone" | It stands for what is listed as a leftover, with the exceptions the user decided: the daemon ends a recorded harness whose sidecar is certainly gone (decision 88; 6.5), and what a dead generation left is ended before its agent is recovered (decision 94; section 9) |
| §5 | "Unverifiable processes are not signalled" | At a close, a process tied by the tree read while the harness lived, or by its session, is ended whether its marker can be read or not (decision 93; 6.1). Where only a marker ties a process (a crash, a sweep) one that cannot be read is still not signalled. runtime.md section 5 is changed to say so |
| §5 | One marker | A second one where the harness gives it (decision 96; 6.2); and at a crash the session of each recorded command process (decision 97; 6.4) |
| §5 | Measured for Claude: MCP servers are in the harness's group; the marker reaches the tool shell and MCP servers | For Codex neither holds (measured in N2.0): an MCP server leads its own group and has no marker unless the start forwards it; the tool shell leads its own session with its environment withheld (6.1, 6.2) |
| §6 | "No wake at reset" | Read as: workriver sends no prompt of its own. The sidecar learns that the quota is back and the agent is `idle` again (8.2; the user's decision 89) |
| §7 | A failed resume: "a new session whose first prompt is the mechanism guide and the output of `workriver brief`" | The guide is a new thread's instructions and tells the agent to run `workriver brief`; for a resumed thread that holds another guide it is the head of the first prompt written (5.1); the restart is told by an ordinary message (section 9; decision 90), after what the dead generation left was ended (decision 94). Nothing is written to the harness that is not a row |
| §12.1 item 4 | A sweep starts separately and its completion is an event | The signal in 6.5 is sent in one consumer handling. It waits for no exit, so no `hello` can intervene between the observation and its write |
| §12.2 | `NotKnown` signals no process | With the sidecar certainly gone, 6.5 permits a signal only to its rechecked harness. The observation still answers `NotKnown` while it lives. The signal itself changes no row |
| §12.8 | `observe` is a local observation | The real runtime can send the signal in 6.5. The method signature and the stand-in stay the same |
| §12.5 | "When confirmation can no longer come" | No clock says so: an error from the harness, its death or a close (4.4). Not the user's stop: it waits until it can be carried out (decision 137) |
| §12.2 | Observe an unbound agent again at a deadline | Observe on child exit or lock release. With the lock free, recheck a live harness or wait for a generation-only file to reach 5 s (2.6) |
| §12.2 | A `starting` row, `NotKnown`: "stays `starting`" with the end left open | 2.7 |

## 14. Slices, acceptance, and what is open

### 14.1 The slices

Each is its own branch and review. "Scripted" is the probe's local Responses stream under
the real `codex`; "fake harness" is a test program that speaks a ten-line protocol through
a test adapter, so the core is tested with no Codex at all.

**After decisions 102 to 115**: the rows below say what each slice was planned or built
to do. Where one names the sidecar's queue, a held prompt, `busy` or a prompt that is
`not_issued`, read section 15: no prompt is held, and a slice still to build is built to
the new frames (`take`, `more`, `used`). N2.1 is merged; what of it changes is 15.2 to 15.6.

| # | Builds | Proves | Makes real |
|---|---|---|---|
| **N2.0** (a spike) | Nothing kept: the questions 5.1 still lists (every kind of server request; the session, group and readable environment of Codex's tool shells and MCP servers; the marker for MCP servers; the echo at a 429; the item states that prove an answer and what else can resolve a request before its response; the idle rate-limit push, signed in; what an automatic review's refusal sends; managed settings and shell start-up files) | The fallbacks of 5.1 that still depend on an answer | **Done**: 5.1's second table, 5.5, 6.1 and 6.2 are written from it; it gave decisions 92 and 93 their facts and found the question that decision 91 answers. Two probes followed it: one retry after a denial (5.5), what a normal exit leaves (6.1) |
| **N2.1** | `workriver-sidecar`: **the core as a function of one input (4.4)** and the loop around it; the file, the record with its five steps, the queue (**removed by section 15**), turns as spans, the notices in `seq` order of the sidecar's own generation, the protocol's types, what it does with what it does not know and the three `then` (3.2); the fake harness; **a test daemon endpoint** (a WebSocket server of the tests that speaks the fixture frames); **the frames as JSON fixtures both sides' tests read**; **a `tool` row's `pid`, `start` and `sid`** (decision 97, added after its first build: the fake adapter gives a pid, the loop reads the other two); **`event.raw` and `frame` rows** (decision 98, the same) | A `tool` row of a living process has the three, and one of a process already gone has `pid` alone; **every line the fake harness wrote, but a delta's, is in exactly one row's `raw`, byte for byte, a line that gives no event and one that is not UTF-8 included; a delta's line is in no `raw` and its text is in a `delta` row; a page read returns no `raw` unless asked, and returns the `seq` it looked up to when every row it passed was a `frame`**; a `tool` row gets `start` and `sid` only for a process under the harness; one effect; the order of 4.2 under a kill at each step (a fail point named in the environment, the real process killed); a stop and a close acting when read; an error reply to a prompt write and a stop with nothing to interrupt each leave the receipt `no_echo` after the span ends (**as built; section 15 makes the first `refused`**); a late confirmation binds and settles the delivery on the matching span; `recorded`'s three answers; **a file that already holds an earlier generation's `closed` and `stopped`: the new generation sends none of them**; an unknown `what` ends "not supported"; each `then`; the lock taken on a retry and refused to a second sidecar; **the file opened read-only after its writer was killed (SIGKILL) mid-write**, and a reader that holds no transaction open | "The protocol's language-neutral tests"; README 9.1 item 23 on disk, the sidecar's half |
| **N2.2** | The daemon's real runtime and the sidecar's entry, **in full in 14.1.1**: `http` with `GET /api/sidecar` alone; `node`, the assembly; in `agents`, the real `Runtime` and the seam's additions of section 12; `workriver host --dir`; in the sidecar's core, `take.turn` and the stop of decision 137 (4.5) | **The acceptance list of 14.1.1**, with a real sidecar process over the real WebSocket and the fake harness: each kind of delivery end to end; the daemon killed and started again stops no agent and applies nothing twice; a connection cut against a process killed; a sidecar killed, and the next generation only after the old one is settled; both killed; a pass that spawns many; the launch deadline; the entry's refusals and bounds. (N1's invariants test already runs on the real core and the fake harness: it was merged so) | "Connection lost against process dead"; "a daemon restart that stops no agent and applies no event twice"; inputs.md 4.7 |
| **N2.3** | **In full in 14.1.2.** Close and sweep: 6.1 to 6.4 (**the runtime's sweep itself**: N2.2's only reports that it failed, 14.1.1), the signals of 6.5, `machine.sqlite`, the process read, the signal as a close by hand; **the close ends what is tied by the tree or the session** (decision 93); **the second marker** at a close, at a dead generation's sweep and in the process list, from whatever the adapter names (decision 96; the fake adapter names one); **the sweep before a recovery** (`SweepTarget::Before`, section 12), and the spawn that waits for it (decision 94); the force-end's one end and the start button's state (decision 95) | The close fence against a real spawn (a close in the first `owed` starts nothing; a close mid-turn; a held prompt `not_issued`); leftovers in three kinds, each checked again before a signal, with a process that changed identity between the checks; **the marker still read from a process that called `setsid` and from one that forked twice** (the user's acceptance, 2026-11-28); **a child of the harness that leads its own session with no readable marker, and a process under it, are ended by the close after pid and start time are read again, one whose pid was taken by another process is not signalled, and a subtree with another start's marker is ended with the agent, while this directory's daemon and what is under it are never signalled** (6.1; decision 154); a close whose harness is already gone goes by the markers alone; **a process with the second marker and no marker of ours is ended by a close and by a dead generation's sweep, and is never ended or listed as a leftover while a generation of that session is starting or alive** (6.2); **a crash sweep ends a process in the session of a recorded command with no readable marker, and takes nothing of a session whose number names a process with another start time or no process at all, whenever its members were born** (6.4; decisions 97, 145); **a recovery ends what the dead generation left before the new spawn, never after it, and spawns all the same when something could not be ended** (section 9); after the user's force-end the agent stays ended, and a manager that crashed is recovered (6.4); a hung sidecar ended by the user's sweep and by nothing else; **a harness that outlives its sidecar ended by the daemon, and not signalled when its pid names another process** (6.5); **a close signals neither its own sidecar nor the daemon, by whatever tie, and never a group: a process in the harness's group that is also in the snapshot gets one TERM and one KILL of its own** (6.1 step 6); **a process nothing structural ties, with the second marker and, in the same complete read, another value of our marker, is taken by no close, sweep or list** (6.2); **after a daemon stopped between a claim and its spawn, the next recovery's sweep ends what the generation that really died left; a sweep that never reports fails the launch at the deadline recorded at its ask, an accepted close then settles, and its late `Swept` starts nothing** (2.7, section 9) | "The close fence against a real spawn"; "leftovers in three kinds"; the Operation cells of inputs.md 4.1, 4.2, 4.5, 4.9, 4.12, 4.13 |
| **N2.4** | **In full in 14.1.3, which was revised after the measuring and holds where this row says otherwise**: `processId` is no process id and gives no `tool` row a `pid` (M6); `isBlocking` is not read and a question is given as a request the harness waits on, by choice; "contract test" here means the use cases, and nothing of a run is kept (decision 167). **First, in the core** (the check of slice N2.1): the core settles a request and its answer by the adapter's two words (`Resolved`, `AnswerRefused`: 14.1.3, rule E) and the harness's death alone, and its own inference (a started item, "the turn went on") goes, with the test that held it; a request that holds nothing, and its time limit (4.5); the way for the adapter to give `guide`, `usage`, `diff` and `expires` (4.3); `leave` (6.1 step 4). Then the Codex adapter, scripted: 5.1 to 5.5, 5.8, with **the question mapped to a `form`** (decision 91), **the `denied` card and its one action** (decision 92) and `second_marker` (decision 96) | **A request that holds nothing leaves the state, the span, a held prompt and `after_turn` as they are, and is in `hello.pending`; with a time limit it is settled `withdrawn` at the timer with nothing written to the harness, is left to its answer's outcome when one is written and unconfirmed at the timer, and an answer read after the limit is "not written (`RequestEnded`)"** (the fake harness, a clock the test moves); **the completed item's frame holds all that its deltas streamed, for each kind of item that streams, and whether the replies to `thread/start` and `thread/resume` give back the tool shell's environment** (4.1); a `question` answered and withdrawn settles by the adapter's word alone; **the retry action against the real binary: the call's shape, `{}` as the request's end, one write for an answer delivered twice, an error reply `refused` and the card closed, a timed-out review with no card**; **`CODEX_THREAD_ID` equal to the session in a tool's process, at a start and at a resume**; **`processId` in the `tool` rows of a command that runs at once and of one that runs after an approval, and whether the second has it before the command ends** (decision 97); the mapping as a use case for each kind of request and each option it offers, the frames after an answered question, and the effect of a refusal on the turn; **the marker on an stdio MCP server of a user configuration, at a start and at a resume** (6.2); a prompt confirmed by the reply and by the echo; no second write; the join (5.3); **an answer racing an interrupt in both orders of writing, and a `resolved` that comes late after a written answer: `answered` at its `resolved`, whatever came between (5.5)**; an unknown server request refused; the 429; **what the model is actually sent as developer and user content, at a start and at a resume** (the guide); usage taken from its own notification | "Per real harness, which branch of the action rule it gives" |
| **N2.5** | Approvals through `inputs` (X19, `pending` in `hello`), output reads (section 7), `head`; **the two new cards**: a `question` (the flat form: text, choices, another answer typed) and a `denied` (the command, its cwd, the rationale, "approve one retry"); a `kind` the page has no card for drawn from what the request has (3.2) | An answer from the page's call to the harness and back; one answer in flight; a request gone with its generation; **a form's answer stored and delivered whole; a `denied` card open while its agent is `idle` or `working`, answered once, "answered: approve one retry" at the reply to its call, `gone` with its generation, and closed as "not approved in time" when the sidecar settles it at its limit, after which `team finish` and `intent done` are no longer refused for it; its texts chosen by `kind`** (5.5) | The Approval cells of inputs.md 4.1, 4.2, 4.5, 4.7, 4.8, 4.9, 4.12; perf.md item 14 |
| **N2.6** | Reminders, quota, the restart message in its two texts (decisions 90, 94), detection with models | Each row of runtime.md section 6 by a clock the test moves; no reminder twice; **one restart message for each generation above the first, by `resumed`, in the agent's place, and none for a first generation**; quota in, kept across a reconnect and a daemon restart (`hello.quota`), and out only on `ordinaryUsageAllowed: true` | The idle reminders and quota of the N2 row |
| **N2.7** | The case table's sidecar cells end to end with a real sidecar and scripted Codex; measurements | Every Message, Approval and Operation cell of 4.1, 4.2, 4.5, 4.7, 4.8, 4.9, 4.12, 4.13; perf.md item 22; **the file's size with `raw`** (4.1); a sidecar's memory and idle CPU (the user asked for a lean sidecar with a budget: reported, with a budget proposed from the number) | "The case table's sidecar cells for real, with kills on disk" |

**N2.5's daemon half is built by N4** ([page.md](page.md) 21.1, 21.3): approvals through
`inputs` (slice A2), the output reads and `head` (slice A4), on the fake harness, and the
cards on the page (slice P6). **N2.5 stays, as the acceptance of its row above with a
real Codex**, after N2.4, A2, A4 and P6: the option sets through the card, a form's
answer whole, a denied request's minute and what its end releases. It is not closed by
N4's own acceptance.

N2.1 before N2.2 (the daemon needs a sidecar to talk to); N2.3 and N2.4 after N2.2 in either
order; N2.5 and N2.6 after N2.4 (quota and the model list are the adapter's); N2.7 last.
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
| `agents`: a connection (in `attach`) | Its number from one counter of the process (3.6). A reader: the first frame is `hello` within its bound; each frame decoded (3.2), authenticated by `Agents::frame` (S1 to S8 by the frame's kind) and put in the queue against the connection's share; a frame that does not authenticate ends the connection; the socket's end is `Disconnected`. A writer: the frames `publish` gave, through a buffer of 256; a full buffer ends the connection and `publish` answers `false`. Ping, and the silence bound | 3.1's table; runtime.md 12.1 item 4 |
| `agents`: the real `Runtime` | Made with: the data directory, the port, the login shell's PATH (2.1), the machine's tag for the marker (6.2), **the command line that starts a sidecar** (in the product: this executable, `host`, `--dir`), the queue's handle, the bounds. `spawn`: 2.2 whole (the directory, `launch.json`, the child in its own session with the three variables, `sidecar.log`), and a thread that waits for the child and sends `ChildExited`. `kill` (12.1). `publish`, `hang_up`, `hang_up_all` on its connections. `observe`: 2.6's table and the look it owes with each `NotKnown` (one thread blocked on the lock of a sidecar that is not its child; its timer while a recorded harness runs, or for a young `harness.json`); **it sends no signal**: 6.5 is N2.3's. `evidence` and `notices`: the sidecar crate's reader on `<data>/agents/<agent id>/output.sqlite`; a missing or unreadable file is "unreadable". `sweep`: **it reports `Swept` with `failed` at once**; the sweep itself is N2.3's | 2.1, 2.2, 2.6; 12.1, 12.2 |
| `agents`: the consumer and its shell | "Look at this agent again" as one event from the shell's timer and from the runtime (today's `Deadline`). The launch timer: asked for when a generation is first met `starting`, its event `LaunchDue {agent, generation}`; at it, a row still `starting` at that generation gets `Runtime::kill`. No timer after `NotKnown`. A failed `Swept` asks for a pass again. `Launch.harness_path`. The queue's handle apart from the thread's start | 2.6, 2.7; 12.1, 12.2 |
| `node` (new; [code.md](code.md) 4.3) | Assembly only, in this order: the data directory (2.1); `<data>/lock` (2.1); the store; **the listener, bound** (a daemon that cannot have its port starts nothing that could act); the queue's handle; the runtime, **made by its caller's function** from that handle (`node` has no default runtime); the store's change notice into the handle; the consumer's thread; then `http` serves on that listener (a frame that comes before the consumer takes it waits in the queue). A stop: the listener closes, the thread is joined, **no child is signalled**. What `agents` needs of modules not built (`inputs`, `sync`) is its caller's too, until they exist. Its `run` returns when the consumer's thread ended (12.2) | [code.md](code.md) 4.3: no decision and no recovery logic |
| `workriver-sidecar` | **Decision 137 in the core** (4.4, 4.5), four changes: (1) the situation's `turn` is the span's number only while a named harness turn runs in it (`running` is set), so the naming of the harness turn and its end change the situation and bring a `take`; `free`, the state and the span itself are as before (a span still begins at the write, and the agent is `working` from then). (2) A stop read for the running span with no harness turn in it is "not written: nothing to stop" (`Unwritten`'s new value, 15.2): no outcome `already_ended`, no span ended by it, the adapter not called. (3) Nothing puts a prompt "in doubt" but the harness's death and a close: the two calls that did (the stop that wrote nothing; the reply "nothing to interrupt") go. (4) `already_ended` is left with one source, a turn that is not the running span. Tests in `tests/core.rs`, and the fixture `to_daemon/outcome_nothing_to_stop.json`. A merged test that reaches a prompt's "in doubt" through a stop (the late echo after it among them) reaches it through the harness's death, or goes. **The fake harness's protocol gets one script, `late`** (below). **The fake harness's program and the role "run the sidecar's loop with the fake adapter" move from `tests/process.rs` into `testing`**, so both crates' process tests run the same two | 4.4, 4.5; 12.2 |

**How the fake harness gets in.** The runtime starts whatever command line it was made
with. The daemon's process tests are one test binary with a main of its own (as the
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

**Not in N2.2.** The sidecar's executable as a subcommand of the product's binary,
`workriver host --dir <dir>` (hidden from the help, calling `host::run` with the adapters'
table; turned down: a `[[bin]]` of the sidecar crate): its place is the cutover, when
`main.rs` runs `node`; until then only the tests' binary starts a sidecar (`--host`). 2.2 and 2.4 rest on one
binary (the token variables are two-way because of it; the agent's `workriver` is found
beside the sidecar's own executable). Any route but `/api/sidecar`: T15 and T16 are called as functions by the
tests, which then put `More` in the queue as a route will; the page; the command line.
`inputs` and `sync` (an answer arrives through the tests' own `Others`). The sweep itself,
`machine.sqlite`, the marker scan, 6.5's signals, the sweep before a recovery, the second
marker, the lists of processes and leftovers (N2.3): so in N2.2 **a close of a generation
known dead stays `handed`**, its sweep asked again at the pass's pause, and a generation
above the first is spawned without a sweep before it. Every adapter of a real harness
(N2.4). Approvals through `inputs`, output reads for the page, `head` (N2.5). Reminders,
quota, the restart message (N2.6). A process for the daemon: `main` is still the present
system's.

**Acceptance.** `crates/workriver/tests/process.rs`, unless a line says otherwise. Each
test has its own data directory and port; the sidecars are real processes started by the
real runtime; the daemon is `node` in the test's process, except where it is killed.
**Every wait has a bound** (10 s, with what was waited for in the failure's text; the
launch deadline, the first-frame bound and the silence bound are shortened through the
settings), and **every child a test starts is ended by the test**, also when it fails: a
guard ends, by pid and start time, each sidecar (its role writes its pid in its
directory), each harness (`harness.json`) and the daemon's process. "As the table gives"
is [delivery.md](delivery.md) section 4.

| # | The test | Holds |
|---|---|---|
| E1 | A message for a started agent | The fake harness read one prompt with that action id; the delivery goes `handed`, `effect`; the row is `working`, then `idle`; the positions are at the file's head |
| E2 | An answer to a request the fake harness opened | The harness read that answer once; the delivery ends `effect`; the request is settled |
| E3 | A teamlead's stop of a turn that runs (`Agents::stop_turn`, then `More`) | One interrupt is written; the turn ends interrupted; the stop ends `effect`, and the message as the table gives |
| E3a | **A stop given before the harness has named its turn** (script `late`): `tests/core.rs` of the sidecar, and here | Before the release: the `take` states `free: false` and no turn; the stop stays `waiting` and the harness read no `stop` line; the row is `working` in that turn; the message is `handed`. After the release: a `take` that states the turn; the stop is handed, one interrupt is written, the turn ends interrupted; the stop ends `effect` and the message as the table gives (`taken`, then `no_effect`, `stopped`) |
| E3b | **The harness never answers** (script `silent`), a stop given, then a close | The stop waits for as long as the test looks, and nothing is written to the harness; at the close's arrival the stop is `moot`, `agent_closed`; the close is carried out, the message ends `unknown`, the row is `closed` |
| E3c | `tests/core.rs` only: a stop read for the running span when no harness turn runs in it (its harness turn ended, a request keeps the span open); the reply "nothing to interrupt" with a prompt of the span unconfirmed | "Not written: nothing to stop", no span ended, no `already_ended`; the prompt keeps `possibly_issued` and no outcome. `already_ended` only for a turn that is not the running span |
| E4 | A teamlead's close of a running agent (`Agents::close`, then `More`) | The harness and the sidecar are gone and the lock is free; the row is `closed` with its outcome; the close ends `effect` and what waited for the agent ends by row 9; a connection with that sidecar's token is refused |
| E5 | A close that arrived while the agent was `starting` | It is first in the first `owed`; no harness is started (`harness.json` has no process); the row is `closed` |
| R1 | **The daemon's process killed (SIGKILL) while a turn runs**, a daemon started on that directory and port | The sidecar and the harness are the same processes; the row never was `stopped` and its generation is the same; the harness read the prompt once; the delivery is in the state it had |
| R2 | As R1, and the turn ends while no daemon runs | After the start, `turn_ended` and what followed are applied once from `events {after}`: one end for the message, one system message at most, the positions at the file's head; a second restart with nothing new applies nothing |
| R3 | A second daemon on the directory of a running one | It says so and exits; the first is untouched |
| C1 | **Every connection cut, no process killed** (`hang_up_all`) | Each sidecar says `hello` again; no row becomes `stopped`; no generation is claimed; nothing is written to a harness twice |
| C2 | A sidecar stopped (SIGSTOP) past the silence bound, then continued | The daemon ends the connection; the row is `lost`, never `stopped`; after the continue it binds again and the row takes its `hello`'s state |
| K1 | **A sidecar killed (SIGKILL) while a turn runs**, of an agent workriver recovers | The harness goes with it; the child's exit brings the observation; the row is `stopped`; what was handed is settled from the file. **At the claim of generation 2 nothing handed to generation 1 is in progress and its file is read to its end**; generation 2 is spawned once and resumes the session; the message that may have reached generation 1 is not given again, and one that waited is |
| K2 | A worker's sidecar killed; its teamlead's resume | The same order; no generation is claimed before the resume |
| K3 | The daemon restarted while a sidecar lives; that sidecar killed later | The lock's thread brings the look; `lost` becomes `stopped` by itself, with no timer |
| K4 | **Real files**: with no daemon running, a harness that exits before it is up; the sidecar writes `stopped` and exits; a daemon starts | The row was `starting` with no close: the death is recorded, the file's `stopped` is applied from the file, the launch fails once with the file's reason, and no second generation is claimed before the file is read to its end |
| B1 | **Both**: the daemon killed, then the sidecar killed, then a daemon started | As K1 from the start's first observation: `Dead` by the free lock and the harness that is gone |
| B2 | The sidecar killed, and the daemon killed before it handled the exit; a daemon started | The same end as B1 |
| S1 | **A pass that spawns eight agents**, the first ones' `hello` already in the queue when it ends | Eight children, one per generation; each binds; no launch fails; no second generation |
| S2 | An agent looked at again while its sidecar has not yet taken its lock (the role waits before it does) | `NotKnown` without looking, since the runtime holds the child: no launch fails, nothing is claimed |
| L1 | **A sidecar that never says `hello`** | At the launch deadline the runtime kills that child; its exit and the observation fail the launch with a reason; nothing of it runs |
| L2 | A sidecar that says `hello` and whose harness never comes up | The same; the harness is gone with its pipes |
| L3 | A row found `starting` at the daemon's start, its sidecar alive and silent | The deadline is set again; at it nothing is signalled and the row stays `starting`; when the test ends that sidecar the lock's look brings `Dead` and the launch is claimed again |
| L4 | A close accepted while `starting`, and the sidecar never connects | At the deadline the generation is known dead and the daemon hands the close itself; **the sweep is asked, reports that it failed, and is asked again at the pause, never two at once**; nothing starts the agent meanwhile |
| A1 | `/api/sidecar` with no token, an unknown one, an ended one, an agent's | Refused before the upgrade |
| A2 | A first frame that is not `hello`; none within the bound; a `hello` that names another agent; a frame over the size bound; a frame after its token was ended | Closed and nothing bound, for the first two and the fourth; the binding is the token's agent, for the third; the connection ended, for the last |
| A3 | More frames than the buffer holds to a sidecar that reads nothing | That connection is ended and `publish` answers `false`; another agent's frames go on |
| A4 | The thread of the consumer ended by a panic in the runtime's `hang_up_all` (`tests/node`, a runtime of the test) | `node`'s `run` returns the error |

Already held by the merged tests, and not repeated with a process: a daemon stopped
between `handed` and `ask`; a fault between a manager's two units; three bindings ended
on one report (`tests/consumer.rs`).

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
and takes a signal as a close by hand; a `tool` row keeps `pid`, `start`, `sid`, **read
without the parent walk 4.3 asks for**; the sidecar takes its lock itself, after it was
started; the consumer keeps the launch's timer and the set of sweeps it started, starts a
dead generation's marker sweep and applies its `Swept`; every path that learns of a death
goes through one function that also owes the file its read (12.2), and this slice adds
no path beside it. **Not there**: steps 3, 6 and 7 of 6.1; any read of an environment in
the two new crates; `machine.sqlite`; a sweep that does anything; 6.5's signals; the
sweep before a spawn; the process list; a second marker; a boot in any identity.

**Taken out by this slice**, each because a rule makes it unnecessary:

| Gone | Why it is not needed |
|---|---|
| The sidecar's own taking of the lock after its start, and its 2 s of retries | It is born holding it (6.0, B1) |
| "A spawn under way" and "the child it holds" as reasons for `NotKnown` without a look | The lock is held from before the spawn, so the look says it |
| The consumer's set of the sweeps it started | One execution per action id is the runtime's (B4) |
| The consumer's launch timer as the keeper of the deadline, and the deadline "set again" for a row found `starting` | The deadline is recorded with the launch's action (B8) |
| "A generation above the first" as a case | Every spawn has the sweep before it (B3; decision 144) |
| Any signal to a process group | A5 |
| The send by number where no pid descriptor is to be had | A3 |

**Built, commit by commit.** Each leaves `cargo test --workspace` green on macOS. Names
of files, types and functions are **[two-way]**. A commit corrects the sentences of this
file that it makes untrue, runtime.md 12.8's sketch of the trait, and the header of the
runtime's file.

| # | Where | Built | Rule |
|---|---|---|---|
| 1 | `agents/sidecars.rs` becomes `agents/sidecars/` | **A move, no behaviour.** `mod.rs`: the settings, the bounds, the type, `Runtime` for it. `connection.rs`: a connection from its upgrade to its end, `publish`, the hang-ups. `files.rs`: what is opened, removed and renamed inside an instance directory, `launch.json`, `sidecar.log`. The login shell's PATH (two functions) moves to `node.rs`. **One private-directory function in `workriver-sidecar`, with two entries, and each caller keeps the policy it has today**: `check` is the data directory's (made 700 when missing; one that is there is used when it is a directory of this account with no group or other bit, whatever the owner's bits, and refused otherwise, before the lock or the store is touched); `repair` is the instance directory's (made, or set to 700 through its handle). No test changes but an import's path; one is added for an owner-only directory that is not 700 (accepted) beside the 755 one (refused) | 2.1, 2.2 |
| 2 | `workriver-sidecar`, `process` | **Rule A's reads and its one send.** The wait for a held child, one function (macOS reports a stop to a wait that asked for exits only: the report is taken by a wait that asks for no exit; the function says whether the child exited and is still held, or was reaped by that second wait, and the runtime's exit watcher calls it under the lock it has). **The boot** (A3), from the system's own source on each, a failed read an error and never a value. The table: every process of this account as (pid, start, parent, group, session), a session's start read again after `getsid`, and of every other account's process the system shows its (pid, start, parent) alone, for the walks of A2 (macOS `KERN_PROC_ALL`; Linux `/proc/<pid>/stat`; a row the system does not show is left out, never a failure of the whole); the named variables of one process from one read of its environment, values only from a complete, unambiguous read (A4); **whether a process holds a descriptor of a given file** (the same device and file: macOS by the system's list of a process's descriptors, through `libproc`, which this crate already uses; Linux by `/proc/<pid>/fd`; a list that cannot be read is no answer. Today this exists only as a helper of the daemon's process tests, `holds_file`, which on macOS runs `lsof`: the product's read is built here and that helper is replaced by it); behind one trait, with the real table and, under `testing`, one a test scripts and whose sends it can read. **The send**: one function, the only place of both crates that signals a process, the held child included, in one order at every moment, and only to an entry of a set: never its own pid; the daemon's identity read again, the one the set's read named; the held leader's lock, had from there to the signal, so that its pid ties anything only while it is held; the hold (Linux: the pid descriptor); for a process an environment admitted, that environment read again by the same standard, and for no other; and last, adjacent to the signal, its row: its identity, its account, its own session where a session tied it, or for the held child whether it is still held, under the lock every reap takes; on Linux through a pid descriptor or not at all. **The set**: entries of (identity, tie), built from one read of the table with A2's drop of the daemon and what stands under it in that read, signalled one by one, giving the three lists and `incomplete`. Carried from the present system's `common/process.rs` by copy (it keeps its own until the cutover), without its send by number. The start time stays in the unit the merged code writes (4.3) | A2 to A5 |
| 3 | `workriver-sidecar`: `launch`, `host`; `node.rs` | **What is written down carries its proof.** `harness.json` and the `launch` row gain `boot`. A `tool` row gets `start`, `sid` and `leader` only after the parent walk shows its process under the harness (4.3; the walk was not built), and `leader` only when the session's leader could be read then. **The daemon writes its identity into `<data>/lock`** (2.1); the development entry's one removal of every `WORKRIVER_*` from its environment, before any thread (page.md 21.2 rule 2), is the only one | A1, A2 |
| 4 | `agents/sidecars/`, `workriver-sidecar`: `host/lock.rs` | **Born holding the lock** (B1): `spawn` takes the lock (or has it, commit 7), writes `launch.json`, and the child inherits that one descriptor beside its standard streams; the daemon's copy is closed after the start. The descriptor is marked to close at an exec from its opening, cleared in that child only, and closed in the daemon without an unlock. The sidecar checks that the descriptor is its directory's lock, locks it with the call it has, marks it again, **writes its identity into the lock's file**, and retries nothing. The two rows of `observe` that answered without a look go; the look says whether the lock's file names a live sidecar. **The merged test of a sidecar that gets the lock at a retry is replaced** by N1 and by the direct refusal of a second sidecar, which stays | B1; 2.2, 2.3, 2.6 |
| 5 | `workriver-sidecar`: `adapter`, `core`, `host/tied.rs`, `host/ending.rs`, `testing` | `Adapter::second_marker(&self, session)`, none by default; the fake names `FAKE_SESSION`. **One path for every close**: the core asks for the end whatever became of the harness (never started, running, exited and held, reaped), and the host takes the snapshot with the ties that are certain then (6.1 step 3) and the daemon's identity. The ending machine holds the set and signals it at its two moments, one process a signal, with a new scan for the two markers at each; **no call signals a group any more**, in 2.8 and in a failed start as well. The outcome is the set's three lists and `incomplete`. The fake harness: the script `spawn` (below); **a resumed session is reported as the session it was asked to resume** (it reported a new one made from its pid) | A1, A2, A5; 6.1 |
| 6 | `agents`: `sidecars/processes.rs`, one read in `mod.rs` | `Runtime::processes(second)`: one read of the table: every process whose marker has this directory's tag, and every one with a readable environment, no marker of ours, and one of the (variable, value) pairs asked for. `Agents::processes()` asks with the second markers of this machine's agents that have a session, and groups by 6.3. **An entry is what a sweep will need of it**: pid, start, boot, the marker as `name=value`, its agent, whether the lock's file names it as the sidecar, and the fence, read as one fact (6.3); as what it is listed is the page's grouping beside it. The harness a dead sidecar left is an entry by `harness.json`. The runtime is made with one more function, (harness, version, session) to (variable, value) (the version since N2.4's commit 3): the adapters' table in the product (empty until N2.4), the fake's in the tests | 6.3; A4; B5 |
| 7 | `agents`: `sidecars/hand.rs`, `sweep.rs`, `record.rs`; `runtime.rs`; `consumer.rs`; two reads in the sidecar crate's reader | **The hand** (rule B): per agent, the one place the daemon takes the lock, inside a turn (an execution's or a reader's), the lock's one waiter (which lets the lock go at once and wakes those put aside), the executions in their turn. **The sweep** for `Processes`, `Marker` and `Before`: registered as running by the function that owns its one `Swept` (a guard that reports `failed` if it is dropped without an end: a thread that could not be started, an error, a panic); the record `accepted` (the target it was first asked with, found by its id alone and read before the request, which only makes a record that is not there; with the launch's deadline, for `Before`), `possibly_issued` written once before the first signal with the outcome the action has if it is never heard of again, `done`; for a launch also `may_have_run`, written after `launch.json` and before the child; a record found `possibly_issued` with no worker running is `done` with that outcome, nothing sent. An execution put aside for the lock holds neither the lock nor the turn. TERM, up to 2 s, KILL, up to 3 s. `record.rs` is `<data>/agents/machine.sqlite`, the sidecar crate's `action` table by its schema text, with the agent, the deadline and the mark beside what that table has. The sequence for a generation that does not answer (6.4). After `Before` the runtime keeps the lock, answers `Observed::NotStarted`, and `spawn` uses it: a spawn only with the lock kept since that sweep (B3), so its end lets go only the turn that lock held; an interrupted `Before` keeps no lock and starts no spawn, as a superseded one. **The consumer**: its set of sweeps goes; every generation it may spawn, or that the runtime says was not started, gets `Before`, and its spawn at the `Swept` whose action names it, in the unit that already checks the row, a close and the team; `spawn` refuses a launch past its deadline, and the consumer's timer is asked with the time the runtime gives. **14.1.1's L4 counts the asks of `Marker` alone** (it counted every sweep call, and `Before` is one now) | B2 to B8; section 9; 2.7 |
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
| The agent stays ended after the user's force-end (decision 95) | The row is `closed` and nothing claims a generation (U1, U2) | The start button: the page (N4) |
| The user's sweep | The runtime's execution, called by the test with entries as `Agents::processes()` gave them (U1 to U4). **What an entry and a receipt hold is fixed here** (6.3; inputs.md 2.4), so that the order can carry it | The order, its authorization and its receipt end to end: `inputs`' slice |
| inputs.md's Operation cells 4.1, 4.2, 4.5, 4.9, 4.12, 4.13 | What the runtime and the rows do in each | Each cell end to end from the user's entry: `inputs`' slice, and N2.7 with a real sidecar |
| The lists on the machine page and on an agent's line | `Agents::processes()` (G1); the `unverifiable` and `incomplete` of the last outcome, in `agent.close_outcome` and the sweep's record | The page (N4) |

**The script `spawn`.** The fake harness reads shapes, one a line, from the file named by
`FAKE_SPAWN`, starts each, writes shape, pid and start to the file named by
`FAKE_SPAWNED` (the test's guard ends them by it), then runs as `hold`. A started process
is the tests' binary in a role that only waits, unless the shape says otherwise. **A test
reads each shape's relation to the harness (parent, group, session, what its marker read
gives) before it acts, and fails on a shape that is not what it says.**

Every process of a shape ends through its own stop channel (the stop file, or on macOS
the FIFO beside it for those that are `/bin/sh`), and each line it writes carries the start
its creator read while it held the process; **the test's guards end nothing by a number**:
what the test holds it ends by its handle, the rest through those channels (the fake
harness and the member of its group watch a stop file of their own), and every recorded
identity is checked gone after each test by reads that fail the test when they fail.

| Shape | Is |
|---|---|
| `child` | A child in the harness's session and group, the marker inherited |
| `own` | A child that leads a session of its own and whose environment cannot be read, with one process under it, started before the child became unreadable. macOS: `/bin/sh` after a fork, waiting for a line of the stop channel's FIFO. Linux: the role made not dumpable |
| `quiet` | As `own`, but it stays in the harness's session and leaves only its group |
| `session` | A child that called `setsid`, the marker inherited |
| `far` | `setsid`, then forked twice: parent 1, the marker inherited |
| `other` | A child **that stays in the harness's group** with a marker of another start (this agent and generation, another directory's tag), and under it one process **started with the marker removed and one unrelated variable**: the agent's by the tree all the same |
| `second` | As `far`, the marker removed, `FAKE_SESSION` set to the session |
| `both` | As `second`, with a marker of another start: once another agent of this directory, once another directory's tag |
| `command` | A child that leads its own session with an unreadable environment, reported in a `tool` line `started` with its pid, never `completed`. Under it: one process with no marker that ignores TERM; one that shows another agent's marker of this directory; one that shows another directory's tag (all three in the command's session, which ties them) |
| `daemon` | A process under the harness, in its session, with `FAKE_SESSION` set and no marker, whose identity the test writes into the data directory's `lock`; one process under it |
| `foreign` | A stand-in for a daemon of another data directory under the harness: it removes the marker, names itself in its own `lock`; under it `fsidecar`, under that `fharness`, under that a `child`, each with the other directory's tag |

**Acceptance.** "Pure": on a scripted table, any system. "Sidecar":
`crates/workriver-sidecar/tests/process.rs`. "Daemon":
`crates/workriver/tests/process.rs`. 14.1.1's rules hold. **Both process test files and
commit 2's unit tests run on Linux as well as macOS** before the slice is delivered; a
Linux run in which the reader may read every process (root) does not count for the cells
that need a refusal, and each such test asserts the refusal first. A test that says a
process was not signalled reads the table's sends or sees the process alive afterwards,
never only a list.

| # | Where | The test | Holds |
|---|---|---|---|
| P1 | Unit, both | Commit 2's calls on real children: the table's row of a child, after `setsid`, after two forks; of one variable: there; **not there in an environment that has one unrelated variable**; not shown (macOS `/bin/sleep`; Linux a live child made not dumpable, the refusal asserted first); **started with no environment at all** (Linux: not shown; macOS: a complete read with nothing in it); of a process that went. A child stopped and continued; an exited child held, then reaped. **The boot**: read twice gives the same; it is not the boot time. **The records**: a macOS record cut after its arguments, cut inside its environment, or ending right after a variable shows nothing; one with the environment's end shows it, an empty first argument included; Linux `stat` with any bytes in the name, `Z` with one thread and with two, `X`; **a child whose environment names one variable twice with two values** (made so by `execve`) | A value only from a complete read; "nothing in it" is not "not there"; a stop is no exit; held and reaped are told apart; two values of one name are none |
| P2 | Pure | The send and the set: the acting process carries the marker looked for, beside one that may be signalled; the daemon's identity among the candidates, by each tie; an identity that names another start at the read before the signal; Linux with no pid descriptor; one that survives KILL; one gone; the same pid and start under another boot; the same boot with the calendar moved (the boot time differs, the boot does not); **the boot's read fails**; the daemon's identity cannot be read; **a candidate whose parent is not in the listing, or whose parent row started after it, at the scan and at a later moment's; the daemon as pid 1 with a direct child carrying our marker, and a pid 1 that is not the daemon; a child of the harness and a member of its session born after the snapshot; a daemon read that takes the close's time, and one that hangs** | The unknown candidates are `unverifiable` with why and get nothing, the held child alone is signalled; the daemon as pid 1 keeps its child out, the other pid 1 is the root; the ones born after the snapshot are taken by their tie at the rescan, no environment read, and signalled; the slow read starts no hold; the hung one costs its share and no more, only the held child is signalled, the outcome `incomplete`. The acting process and the daemon are in no set and no send reaches them; the other is signalled once a moment; `unverifiable` and no send for the third and the fourth; `alive`; `ended`; another boot names nothing; the moved calendar changes nothing; with no boot nothing compares and nothing is sent; with no daemon identity only a held child is signalled, the rest `unverifiable`, the outcome `incomplete` |
| P3 | Unit, Linux and macOS | A `launch` row and a `tool` row written by the writer and read by the sweep's reader; a start time as the merged code writes it, read back equal for a live process (Linux: with the system's tick rate); a row written before this slice (no `boot`, no `leader`) | They agree in fields and unit; the old row ties nothing |
| T1 | Sidecar | `own`, a close | Both processes ended, in `ended` with an empty marker; before the close the test shows that neither has a marker read or the harness's session |
| T2 | Sidecar | `other` and `child`, a close | `other`, the unmarked process under it and `child` are ended, by the tree, whatever `other`'s marker says (decision 154). Pure: a process the tree or a session ties, with an environment unreadable, empty, or changing between reads, is ended with **no read of any environment** (the scripted table's reads counted); no send but to single processes |
| T3 | Sidecar | `second`; `both` in its two forms; a close | `second` is ended, listed as `FAKE_SESSION=<session>`; neither `both` is signalled or listed (nothing structural ties them, and the read that shows the second marker shows another value of ours). Pure: a process nothing structural ties whose read is not complete (withheld, cut, ambiguous, failed) is not admitted and not listed; one admitted whose read is not complete at a send is `unverifiable` and gets nothing |
| T4 | Sidecar | **The harness reaped before the close**: `session`, `far` and `quiet`; the harness ends by itself; the test waits for the `stopped` row; the endpoint gives the close in its first `owed`, before `events` | Before the close: each one's marker read directly, and `quiet` in the harness's former session. After: `session` and `far` ended, each by its marker alone; `quiet` alive and in no list |
| T5 | Sidecar | 14.1.1's E5 run again as the control of T4 | No harness was started; the same close path gives an empty outcome |
| T6 | Sidecar | A close while the leader has exited and is held (a group member that ignores TERM keeps the end open), with `quiet` (in the session, outside the group, no marker) and a process of the test's own whose parent is the dead leader's former child | `quiet` is ended, by the session alone; the other is not signalled: the parent ties nothing then |
| T7 | Daemon | TERM to the sidecar of a running agent, no close given | The harness, identified before, is gone; the row is `closed`, by workriver |
| T8 | Sidecar | A `tool` line that names a process under the harness; one that names a live process of the test's own (the existing test gave the harness's own pid) | The first row has `start`, `sid`, `leader`; the second has `pid` alone |
| T9 | Sidecar | **This directory's daemon under the harness**: `daemon`, a close; once more with the data directory's `lock` unreadable, and once with it cut short. **And a daemon of another directory under the harness**: `foreign` | The named process and the one under it live, in no list, though parent, session and second marker each reach them; the rest of the set is ended. Unreadable or cut short: only the harness is signalled, the others are `unverifiable`, the outcome `incomplete`. **The other directory's daemon is ended by the close together with its sidecar, its harness and what they started** (decision 154). Pure: the daemon named at the scan and another one named at a send: nothing but the held child is sent to |
| G1 | Daemon | The list: `far` and `second` of a running agent; again when it is `stopped`; `both` in its two forms | Running: both the agent's. `stopped`: both leftovers. `both` with another local agent's marker: once, under that agent. With another directory's tag: not listed. Each entry has as what, its boot and its fence |
| G2 | Daemon | **An entry is one fact**: a stopped worker with a `second`; the list's read held between the row and the table while the worker is resumed; released. And the replay: the entry a list really gave before the resume (the old fence), swept after the new generation stopped and the daemon restarted | The read is made again and gives the entry as the live generation's, with the new fence: **the list never yields an entry that pairs the old attribution with the new fence**. The replayed entry carries the old fence: `superseded`, nothing sent |
| N1 | Daemon | **Born holding the lock.** With barriers the test holds: (a) the child after its fork and before its exec, the daemon's process killed, a daemon started, the child released; (b) an independent attempt on the lock at each point where the gap was (after `launch.json`, after the fork, before the sidecar's first instruction); (c) another child of the daemon held between its fork and its exec while the sidecar is killed; (d) another child of the daemon that has made its exec and lives on | (a) the new daemon sees the lock held, answers `NotKnown`, claims nothing and replaces no `launch.json`; the child binds as the one generation. (b) every attempt is refused. (c) the lock is held and the look says "held, by nothing identified"; released, it is free. (d) the lock is free as soon as the sidecar is gone. In all: free after the last intended holder's exit |
| W1 | Daemon | 14.1.1's L4, as it now ends | One sweep; the row `closed`; the close `effect` |
| W2 | Daemon | A worker with `far`, `second`, `command` and `both` in its two forms; its sidecar killed; its teamlead's close | `far`, `second`, the command's process and the three under it are ended, each by its own tie (the session ties the two that show another start's marker, decision 154), **the one that ignores TERM by KILL after the leader went at the TERM**; both `both` live and got no send; `machine.sqlite` holds the action `done` |
| W3 | Pure | The recorded sessions: the leader the same process; a command that does not lead its session, its leader alive; a member born after the command's row; **the leader gone at the read, in both histories** (the recorded session's own orphans; a number that came round, whose new leader has exited); **the leader gone between TERM and KILL, with a member already in the set and one that appears after**; a leader's pid with another start; another boot; a row with no `leader` | The members are taken in the first three. In both histories of the fourth nothing is sent and the members are `unverifiable`. In the fifth the first member gets KILL and the second gets nothing. Nothing in the rest. And **what is read again on the candidate**: a member that called `setsid` after it was taken; one taken by its marker whose new image shows none: no send to either, each `unverifiable` with which |
| W4 | Daemon | W2's action asked again, a new process of that marker started between | The recorded outcome; no send |
| W5 | Daemon | Three failures, each alone: the worker's thread cannot be started; a panic inside it; a table that cannot be listed | Each: exactly one `Swept`, `failed`; the action's record has no `done`; no row changes; one retry after the pause; never two workers of the action. **For `Before` as well**: with the table unreadable no spawn is made; it is asked again; at the deadline the launch fails |
| W6 | Daemon | **A worker held between `possibly_issued` and `done`, and the consumer started again** (a panic made by the test). Then the same with the worker ended and its `Swept` lost with the queue | The new consumer asks for the action and no second worker starts. Released: one outcome, applied once. In the second: the recorded outcome is given and applied |
| W7 | Daemon | **The daemon's process killed after the first TERM of a sweep and before `done`**; a process that ignores TERM in the set; a new process of that marker started before the daemon comes back. (a) The marker sweep of a close; (b) the sweep before generation 2 | **Nothing is sent under that action after the restart.** Its outcome is the one written beside the mark: the survivor `unverifiable`, "interrupted", and `incomplete` says "interrupted". (a) The row closes; one record, `done`; the survivor, the new process and a child the survivor started at its TERM with the marker are leftovers in the list; one with no marker is not found, as stated. (b) The next generation is claimed; its sweep, reading the machine afresh, ends the survivor (TERM, KILL) and the new process; one with no marker is not found |
| W8 | Daemon | **The daemon started by the user with an agent's marker in its environment**, and it starts a process of the test's (through the PATH read's shell) | That process shows no `WORKRIVER_*` variable: the development entry's one removal (page.md 21.2 rule 2) takes them all. The daemon's own, read by the table, still shows what it was started with: the daemon is left out by its identity (T9, P2), never by an environment |
| W9 | Daemon | **What an earlier generation left to look by.** Dead generations swept, each alone, before a spawn: its file made unreadable after it ran with a `second` alive; its file removed; its file replaced by an empty readable one; marked, and nothing of it in the file (the sidecar killed before its first row); one whose harness exited before it came up (a `stopped` row); one that is not marked (the daemon stopped before the mark); one that ran and recorded no command; one with no launch record | First four and the last: `incomplete`, by name, in `Swept` and in `agent.close_outcome`; `second` alive; **the spawn is made**. The other three: complete, nothing found. The test reads the launch record's mark in each |
| V1 | Daemon | A manager with `far`, `second`, `command`, and `both` in its two forms; its sidecar killed | The sweep is asked before generation 2's spawn; the first three are gone when the spawn is made, both `both` live and got no send; **generation 2 reports the session of generation 1** (asserted) |
| V2 | Daemon | As V1, the table refusing every send to `far`; and once to `second` | Generation 2 is spawned all the same. `far` is a leftover, by generation 1's exact marker; `second` is among the live agent's processes, by the second marker (6.3) |
| V3 | Daemon | Generation 2 of V1 starts a `second` and a `far`; the daemon is restarted; then the user's sweep of a leftover generation 1 left (by its exact marker) | **Two assertions**: no automatic sweep is asked for the agent after the restart (the runtime's actions); the user's sweep is carried out, sends to that one leftover and to nothing of generation 2 |
| V4 | Daemon | **The fence, and the mark, at each point a daemon can stop.** The daemon's process killed: while the sweep before generation 2 is held; after generation 2's `launch.json` is renamed and before its record is marked; after the mark and before the fork; and, for a first start, before any `launch.json`. A daemon started. Controls: `launch.json` removed while a marked record of a generation that runs is there; removed where no record is marked | Each time the lock is free and the next generation is claimed, and no child of the stopped start exists. Generation 2 is not marked in the first two (never ran: complete), and marked with no row in the third (`incomplete`). What generation 1 left is gone before the spawn. First control: the fence cannot be read, `failed`, nothing sent and no entry of that generation treated as an old one's; second: 0 |
| V5 | Daemon | **A worker held, then released after a later start of the same session.** The sweep before generation 2 is held before it takes the lock; the launch deadline passes; the user starts the agent again; generation 3 comes up on the same session and starts a `second`; the old worker is released while generation 3 lives, and again after generation 3 was stopped. Once more with a close accepted in place of the new start, in both orders of the close and the release | The launch of generation 2 fails once, on time, while its worker is still held. Released beside a live generation 3 it is put aside (the lock is held); with the lock it reads the fence, sends nothing (the table's sends), ends `superseded`, and its `Swept` changes no row and starts nothing; generation 3's process lives. With the close: the row is `closed` |
| V6 | Daemon | 14.1.1's K2, with a `far` | The teamlead's resume waits for the same sweep; `far` is gone at the spawn |
| V7 | Daemon | **The claim keeps its owner**: a look handled before the `Swept` that waits in the queue; a look after a `Swept` that failed, before its retry; the consumer started again while the sweep runs; the sweep before a spawn whose record could not be written | In each the answer is `NotStarted`, no generation is claimed and the generation is spawned once |
| V8 | Daemon | **The deadline is a time kept with the launch**: the `Swept` handled after the deadline and before the timer; the `Swept` handled before it and the spawn held at its last step until after it; the daemon restarted near the deadline with the sidecar alive and not up | No spawn in the first two; the launch fails. In the third the deadline is the recorded one, not a new one: it has passed when the record says so, the page's line follows, and nothing is killed that the daemon does not hold. And: the first ask held long after the claim's commit (the deadline counts from the ask); the timer fired while the recorded clock says not yet (it is armed again, nothing fails); the restart with the sidecar alive and silent and `machine.sqlite` removed (no record is made, no time kept and no launch timer armed, the launch is not failed, its late "up" completes it, and the sweep before the next generation is `incomplete` for it); the first reads of the deadline failed while the record could not be written, then the record written (the launch is met once a time is read and fails at that deadline) |
| V9 | Daemon | **A start after a recorded close** (decision 144): a worker closed with `far` left `alive` (the table refusing its send); then the agent started again, once with the refusal lifted and once with it kept | Lifted: the sweep before the new generation names the closed one and `far` is gone at the spawn. Kept: the spawn is made, `far` is a leftover |
| V10 | Daemon | **A sidecar that said `stopped` and has not exited** (held by the test before its exit), a `far` of its generation alive; the recovery is asked | The sweep is put aside while the lock is held and nothing is spawned; at the sidecar's exit it runs, `far` is gone, then the spawn. Its record is not `done` before the exit. **While it is put aside**: a close of that agent is accepted and the user's force-end of the old sidecar is carried out (it is not blocked), after which the one put aside finds its launch told off and ends with nothing sent; and, in another run, the look for the new generation answers `NotStarted` the whole time and its deadline fails it on time |
| U1 | Daemon | A manager's sidecar stopped (SIGSTOP) past the silence bound, **the daemon restarted (no child handle)**, the harness and a `far` showing the same marker as the sidecar; a close accepted; the list read; the user's sweep of it. Controls, each made **after the list was read**: the sidecar's entry left out of the order; the lock's file rewritten to name a process that is gone; rewritten to name the `far`, whole and alive. And one made before the list is read: the lock's file names the `far` | Before the sweep nothing is sent. The sweep: TERM to the entry marked as the sidecar, then KILL to it; only with the lock the other entries are checked and ended. After: `Dead`, the close carried out once, the row `closed`; a whole pass of recovery claims no generation. Each control: "sidecar not identified", **no send to anything** (the `far` named by the file is not the marked entry and holds no descriptor of the lock's file), every entry `unverifiable` and still listed. In the last the list marks no entry as the sidecar |
| U2 | Daemon | A sidecar that cannot connect (the daemon on another port); a close accepted; the same sweep | The daemon's sends: one TERM, to the sidecar. The sidecar's sends: its harness. The sidecar's `closed` row is the outcome, and the daemon's step 4 finds every entry gone **A process the harness starts after the list was read** is ended by the sidecar and is in the close's outcome, not in the receipt; with the sidecar unresponsive (U1) the same process gets nothing under the sweep and is ended by the close's own sweep |
| U3 | Daemon | **The path at the act, never as listed**: a `second` listed as a leftover of a stopped worker; (a) the worker resumed on that session, then that sweep; (b) the worker resumed, stopped again, **the daemon restarted**, then that sweep (the process is a leftover once more); (c) the same process listed as the live generation's, beside a close accepted; (d) an entry found by generation 1's exact marker, listed while `launch.json` named 2, the sweep run after generation 3 started; (e) one found by generation 1's exact marker, listed while generation 1 ran, the sweep run while generation 2 is up; (f) the same, generation 2 stopped; (g) a `second` listed as the live generation's, swept alone while it runs | (a) at once, while generation 2 holds the lock: the fence differs, nothing sent, `superseded`, the process alive. (b) the same. (c) ends it. (d), (e), (f): the marker read again, no lock: it is ended, the receipt `ended`. (g) the lock tried once: at once, nothing sent, "its sidecar holds the agent", the process alive |
| U4 | Daemon | **The harness without its sidecar, and the daemon without a handle**: a harness that has become a program whose environment the system does not show, its sidecar killed, the daemon restarted with 6.5's sends refused by the table; a close accepted; **the entry taken from the real list**; the user's sweep of it. Once more on a table with no pid descriptor | The list has it as "the harness its sidecar left". The lock is free, so step 4 at once: it is ended, `Dead`, the row `closed`. With no descriptor: nothing is sent, the receipt names the pid to end by hand; the test ends it, and the next look is `Dead`. **The entry has no marker**: it is "found by `harness.json`", and it goes through the order as written and read back. **An order held at `possibly_issued` in a daemon that is killed there**, the daemon started again and the order asked again: nothing is sent under it, its outcome is the one written beside the mark ("interrupted"), the harness stays; the user's sweep of the list read again, under a new id, has the same end |
| H1 | Daemon | The script `chatty`, once its turn runs (it ignores its closed input and TERM); its sidecar killed; a process of the test's own beside it | The harness is the same process after its sidecar is gone; the table's sends show TERM and then KILL, to it alone, at 6.5's times; the other process lives; then `Dead` |
| H2 | Pure, and Daemon | `harness.json` naming: a live process of the test's with another start; the same numbers under another boot; no `boot`; a generation other than `launch.json`'s; the daemon itself; and the boot's read failing | No send in any. `Dead`, `Dead`, `NotKnown`, `Dead` (2.6), `NotKnown`, `NotKnown` |
| H3 | Daemon | **A start that left no record of its harness**: the sidecar killed between the harness's start and the second write of `harness.json` (the test's hook), the harness alive and showing its marker; then the harness ended by the test | Past the grace the look stays `NotKnown` for as long as that process shows the marker, the page's line names it, and no generation is claimed; after its end, `Dead` |

Already held and not repeated: a close of a running agent (14.1.1's E4, which now reads
the outcome's lists). "A held prompt `not_issued`" of 14.1's row is void (section 15).

**Decided by the user while this was written**: 144 (before every spawn of an agent, what
its earlier generations left is swept, a start after a recorded close included; what
cannot be ended does not stop the spawn and is told) and 145 (with the recorded
command's shell gone, what has its session is shown as "could not be confirmed as this
agent's" and ended by the user by hand). **OPEN, for the user: nothing.**

**Added by the third review**, the only additions, each because the finding has no
answer without it: the sidecar writes its own identity into its lock's file (which
process is the sidecar, after the daemon lost its handle); a launch's record is marked
`may_have_run` (that a generation never ran is otherwise not evidence: only the mark's absence is); the harness a dead
sidecar left is an entry of the list by `harness.json` (an existing record, so that the
force-end can name it). Everything else in that review is answered by the two rules as
they stand, said more exactly.

| Third review | Rule | Place |
|---|---|---|
| A daemon of another data directory under the harness | A1, A2: it is the agent's by the tree; only this directory's daemon is named; its agents are dropped by their tag | 6.0; 6.1 step 3; T9 |
| Which entry is the sidecar after a daemon restart | A1: an identity written by its maker when true; no record is "not identified" | 2.3; 6.0; 6.3; 6.4 step 2; U1 |
| The fence for a first start and a skipped claim | B5: a number wherever it can be read, compared exactly; the mark apart from it | 6.0; 2.2; V4 |
| One put aside blocks what would free it | B6: it holds nothing; `NotStarted` from the ask | 6.0; 2.2; 2.6; V10 |
| A holder before its exec | B1: marked from creation; "held, by nothing identified" | 6.0; 2.2; 2.3; 2.6; N1 |
| A close by TERM reaches past the sweep's list | Not a rule: naming the sidecar asks for the close; each record owns its own sends | 6.4; U2 |
| An old attribution with a newer fence | B5: one fact | 6.3; G2 |
| What is read again on the candidate itself | A1: listed once | 6.0; W3 |
| A lost record gives a complete empty sweep | A4: never ran only on evidence | 6.0; 6.4; W9 |
| A scan that failed: retry or spawn | A4: `failed` holds the spawn, `incomplete` does not | 6.0; section 9; W5, W9 |
| The orphaned harness is in no list | A1: an entry by its maker's record | 6.3; U4 |
| The claim's clock and the timer | B8: the machine's origin; the timer is a prompt | 2.7; V8 |
| A placeholder ages into `Dead` | `Dead` only on evidence (2.6) | 2.6; H3 |
| A stale exact-marker entry: two answers | B2: by its marker's generation when the sweep runs; one answer | 6.4's table; inputs.md; U3 (d) |
| N1, the lock's retry test, L4's count | Not a rule | N1; commits 4 and 7 |
| "Nothing unseen follows" said too much | B3: the lock excludes workriver's acts only | 6.0; W7 |

**Finding by finding, second review**: which rule was incomplete, and where it is
answered. "Not a rule" is said where the fault was in the plan or a test.

| Finding | Rule, and what it lacked | Answered in |
|---|---|---|
| A sidecar's close can take the daemon by its parent, its session or the second marker | A2: evidence against a tie, and the daemon as a named identity. The second execution of the daemon is gone | 6.0; 2.1; 6.1 step 3; commits 2, 3, 5; P2, T9, W8 |
| A recorded command's session takes a member that shows another start's marker | Answered otherwise by decision 154: what a held session ties is the agent's, whatever it shows | 6.0; 6.4; the shape `command`; W2, V1 |
| The boot was a time, which moves with the calendar on macOS | A3: the boot named per system; a failed read is no value | 6.0; 2.4; commit 2; P1, P2, H2 |
| Between a sidecar's start and its taking the lock, a new daemon sees the agent free | B1: who holds the agent had a gap | 6.0; 2.2; 2.3; 2.6; commit 4; N1 |
| A force-end puts the daemon and the live sidecar on the same processes | B1, B2: the live sidecar is the hand; the daemon's part is one signal | 6.4's sequence; U1, U2 |
| The lock's waiter, holding it for a moment, read as a live generation; a wait under a lock | B6: one place takes the lock; held is "later", never "no right" | 6.0; 2.6; commit 7; V10, V5 |
| The harness a dead sidecar recorded, and a held child, were under none of the four ties | A1: "we made it" is the first tie, not a fifth case | 6.0; 6.5; H1, H2 |
| A sweep order replayed after a later start had ended | B5: the fence is durable and travels with the entry | 6.0; 6.3; inputs.md 2.4; commit 6; U3 |
| The force-end is offered where the rule forbade it (the sidecar gone, the harness alive) | B2, B5: the right is the fence and the lock, not "it lives" | 6.4's sequence, step 1; 6.5; 2.6 case 2; U4 |
| The deadline could pass between its check and the spawn, and began again after a restart | B8: kept with the launch's record, read at the spawn under the lock | 6.0; 2.7; commit 7; V8 |
| A sweep cut short repeats its effects on another set | B4: one worker ever passes an action's `possibly_issued`; one cut short sends nothing again and is done with the outcome written beside its mark; who still wants the effect asks under a new id | 6.0; 6.4; commit 7; W7, W5 |
| The control for "readable, no such variable" was an empty environment, which is "cannot be read" | Not a rule: the test contradicted A4 | P1 |
| 14.1 still gave a bound in time; the sweep before a spawn had no foreign-marker control | Not a rule | 14.1's row; W3; V1 |
| The leader must live at every signal, so the sweep's own TERM frees the rest | A1: the tie is asked once, at the read | 6.0; 6.4; W2, W3 |
| A sidecar that said `stopped` still holds the lock: the sweep found "a live generation" and was done | B6 | 6.0; V10 |
| An unreadable record gave a sweep that looked complete | A4: a failed read is never an answer; `incomplete` | 6.0; 6.4; section 9; W9 |
| T2, T6, W7 and V3 could pass without the behaviour | Not a rule | `other`'s unmarked child; T6; W8; V3's two assertions |
| The event layouts lacked `boot` and `leader`; the unit of a start on Linux | Not a rule: 4.3's table was not carried | 4.3; P3 |

Of the first review's findings the second left six not closed: the bound in time (14.1's
row and W3 now agree with 6.4), the empty environment (P1), the sweep before a spawn
without foreign controls (V1), the deadline's effect (V8), the entry's attribution (U3
(b), inputs.md 2.4), and the daemon as a target (T9).

**A listed marker** is `name=value`, split at the first `=` (a value may hold one); it is
empty for a process tied without a marker.

**Limits stated, not asked**: macOS has no hold on a process that is not one's child
(6.0, A3); a kernel without pid descriptors ends nothing but held children, and the
user ends the rest by hand (6.4); the second marker names a session and not a start (6.2);
a daemon in its first moments, before its identity is in `<data>/lock`, is not yet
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

**Not in N2.3.** `inputs` and the page (above). `leave`, and Codex's second marker
(N2.4). The restart message (N2.6). What the daemon's process does when the consumer's
thread ends (12.2). The present system's `runtime/acp/host/close.rs` (the cutover removes
it).

**Size**, estimated: about 3,000 lines of source and 4,100 of tests; commits 5 and 7 are
the large ones.

### 14.1.3 N2.4 in full

**This section is the plan to implement.** No code was run for it but the schema's
generation (below). Where sections 3 to 10 and this plan seem to differ, the sections are
the rule and the difference is reported, not resolved by a guess; the places where this
plan knowingly corrects a sentence of them are listed under "Corrected by this slice".
Everything marked *proposed* is this plan's own and nobody's decision. The plan was
reviewed four times: after the first review it was rewritten whole from its base rules,
and after the second, the third and the fourth it was changed only where a rule had not
been applied to its end.
Nothing below is an exception added for a finding.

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

**Revised again by the user's decision 169** (2026-12-06): **workriver does not verify
what the harness did with an answer.** The revision after the measuring had a rule P
(an answer's record claims what was observed of its item or its turn), the words
`Proved` and `Unproved`, a version gate (decision 161) and cases for each. All of it
is removed: rule E is the small rule it now is, "The version" says that nothing reads
it, and what commits 1 to 3 built of the proof is taken out by one change, "The
removal" (under "The commits"), before commit 6.

**Merged before it**: N2.2 (14.1.1) and N2.3's first part (the sidecar's side of close
and sweep, with `Adapter::second_marker`, which only the fake answers). Of this slice's
matter, already there: the whole path of an answer in the core (`What::Answer`, the mark
before the write, `Adapter::answer`, the adapter's words about a request, `settle_all` at a
death or a close); `form` and an unknown `kind` carried whole; `hello.carries`; `raw` and
`frame` rows; a `tool` row's `pid` with the walk that lets `start`, `sid` and `leader` be
written; `Quota` and `QuotaBack` in the core; the fake harness and its two rigs (the core
driven a step at a time, and real processes). **Not there**: any adapter but the fake,
and any table that picks one; a request that holds nothing, a limit, `expires`; `guide`
in any row, `usage` and `diff` in a `turn` row's writer beyond the last usage; `leave`;
a kept frame of the real binary (the Codex probe kept a selection of 198 frames in a
spike branch, some of them with fields projected away; of N2.0 only the conclusions
written into this file were kept: no report and no frame); a model stream scripted in
Rust (the probes' were Python); on the daemon's side, anything that records a request or
makes an answer (`inputs`: N4's slice A2).

**What this slice changes in `crates/workriver`**, all of it, each in the commit that
makes it necessary so that every commit builds the whole workspace:

- Commit 1: every place that writes one of the fake harness's lines about a request
  by hand (`tests/sidecar_delivery.rs` and `tests/consumer.rs`, each with single cases
  and a random driver).
- Commit 3: every literal of the sidecar's `Launch`, which gets the new field (a struct
  literal names every field, optional or not).
- The removal: the version leaves every asker of a second marker, and the fake's
  lines `proved` and `unproved` leave the two test files ("The removal").
- Commit 7: the line where the runtime is made.

No row is added or changed, and no frame's handling.

#### The base rules

Three, and the cases are derived from them. Each is forced by a decision or by a fact.
(A fourth, rule P, said what an answer's record may claim of what the harness did
with it. It went with decision 169: the record claims nothing of that.)

| # | Rule | Forced by |
|---|---|---|
| **C** | **The adapter says what is so of the harness; the core decides what follows for the record. Neither does the other's part, and what one needs of the other crosses by one named entry of the adapter's interface.** The core reads no `kind`, no option and no frame, and concludes nothing about a harness from what it saw; the adapter keeps no record and decides no outcome. Nothing reaches the adapter by a side way (the process's environment, a file) and nothing it must know is left on the other side | Section 5's first paragraph and section 10 (N3 adds an adapter and nothing else). The fact that what ends a request is the harness's own frame (Codex's `serverRequest/resolved`, or the reply to a call of ours), so a rule in the core that read frames, items or turns would be wrong for the next harness: N2.1's was. The fact that two things 5.1 and 8.2 need were on the wrong side with no way across (the agent's token and the final PATH: in the host; the daemon's `more`: in the core) |
| **E** | **workriver records what it did and what the harness said, and concludes nothing from what the harness did afterwards.** For an answer that is: not written, and why; marked; its exchange with the harness complete, or refused. A request is open until its answer's exchange is complete, the harness says it is over, or its generation is gone, whichever comes first; it is settled once, and an answer marked for it gets its one outcome in that step. **No part of this needs what one harness alone gives**: every word is one a JSON-RPC exchange has, or one an adapter may never say. The end of a turn or of an item names no request; time names none, but for the one limit where no event can ever come | The user's decision 169 («为什么要去证实不证实？ 结束 把状态传过 画面上的agent页面能看到 teamlead也能看到交付物 不是吗？»): what the harness did with an answer is seen in the agent's output and in what the agent delivers. Measured: `serverRequest/resolved` came before the turn's end in races where the answer was not taken (4 of 8 on 0.172.0; M18), so that frame says the request is over and nothing of the answer; and it came after the turn's end in every unanswered control, so a turn's end says nothing of a request (5.5). The user's requirement of 2026-12-06 («现在workriver用到的接口 都必须acp能实现»): what workriver uses of a harness must be something ACP can provide, so an answer cannot wait for a frame ACP does not have. Decisions 87 (events first) and 100 (the one limit) |
| **M** | **Nothing is built on a behaviour of Codex until a use case run against the real binary has shown it.** The case says what Codex is given and what is expected; its verdict, for each version it was run on, is one line of that version's list. **The case is the evidence, and nothing of a run is kept.** One case shows what it triggered and saw, and nothing more: what it did not trigger is "not triggered"; what it did not see before its window ended is "unknown"; a point no counter-frames can be written for is baseline only. None of the three is built on, and none is read as "does not happen". What is not shown takes the cautious branch that already exists (a refusal, a notice, no mapping) and gets no branch of its own | The user's decision 167. The user's rule for this design (an assumption the plan rests on becomes a first step that tests it; what is measured is kept apart from what is assumed). The fact that a kept frame of an old version shows only that the code still reads that old version |

##### What follows from C

- **One predicate, "a request the harness waits on"**, replaces "a request is open" in
  the four places that read it for what is under way: `under_way`, the state `blocked`,
  whether a span begins or stays open, and `after_turn`'s close (4.5; in the code the
  last is read in two places, where a refusal with `after_turn` arrives and where a
  request arrives after one). Everything else about a request (`pending_added`,
  `hello.pending`, `take.open`, one answer, its settling, `gone` with its generation)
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
  row of a confirmed action), so the core keeps it and asks the adapter to put this
  binary's guide before a prompt while they differ; how a guide reaches the model at a
  start and before a prompt is the harness's own way.
- **`usage` and `diff` come with the fact of a turn's end.** The core stores what it is
  given.
- **Which adapter runs is one table, harness name to adapter**, in the sidecar crate, and
  the second marker of (harness, session) is asked of the same table with no harness
  running. The fake is not in it: the tests add it.

**The entries, whole.** Everything that crosses between the adapter and the rest, and
the one way each crosses. The two in bold are new here (*proposed* names); without them
5.1's environment and 8.2's reads cannot be built as those sections say.

| What crosses | From, to | The one entry |
|---|---|---|
| A prompt (with the guide, when the core asks for it), a stop, an answer | Core to adapter | `prompt`, `stop`, `answer` |
| What a line of the harness says; what a timer of the adapter's gives | Adapter to core | The facts of `read` and of `timer` |
| The harness's program and arguments | Adapter to host | `command` |
| **The environment the harness is started with**: `WORKRIVER_TOKEN`, `WORKRIVER_AGENT`, `WORKRIVER_HOME`, `WORKRIVER_PORT` and the final `PATH` | Host to adapter | **The adapter is made with it.** The host builds these five once (one function beside the harness's start, from the agent's token it took out of its own environment and from `launch.json`; the final `PATH` is the one it already computes, its own directory before the launch's) and uses that one value twice: to start the harness's process, and as the second argument of the function that makes the adapter. So what 5.1 sets in `shell_environment_policy.set`, at a start and at a resume, is by construction what the harness's own process has. **Neither the host nor the core writes the value anywhere of its own**: not into `launch.json`, not into a row either of them makes, not into a log; its `Debug` prints the names only. That is a statement about what workriver writes, not about what the harness sends back: a frame the harness returns is kept as received (decision 98) whatever is in it, which is M4's matter (it found that neither reply gives the environment back) |
| **"Something waits for this agent, and the quota keeps it back"** | Core to adapter | **`Adapter::waits`**, called by the core each time it reads `more` while its quota mark is set, and never otherwise. What the adapter does with it is 8.2's table and its own: one read, at most one a minute, and the 30-minute read from then on while no `until` is known. With no such call it reads only at `until` and at a push. The default does nothing (a harness that says by itself when the quota is back needs none) |
| How the harness is asked to exit | Core to adapter | `leave` (below) |
| The second marker of a session | Whoever asks, to the table | `adapter::second_marker(harness, session)` ("The version": no version is asked with it) |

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
queueing and before the bytes are out leaves the mark alone: "in doubt" (`gone`),
`unknown`. The thread already tells a waiting caller whether a write was written
whole (`write_acked`, which the tests' fail point uses); `Written` is that word, sent
to the loop without anyone waiting. **The thread sends it for every write that names
an action** (it knows no kinds); **the core acts on it for an answer alone** and
drops it for a prompt or a stop, which no write settles.

Nothing else is a word about a request or its answer: not an item's start or end, not
a turn's end, not the order of two frames. **What the harness did with an answer is
its output, and workriver draws no conclusion from it** (decision 169).

**Checked against ACP** (the user's requirement: what workriver uses of a harness
must be something ACP can provide). A request with its options and what it is about:
`session/request_permission` carries them. `holds`: the agent waits for the response.
An answer: the response. The request over with no answer: the adapter's own
`cancelled` reply, or the agent's end. `AnswerRefused`, a time limit (`expires`) and
a request that holds nothing are said by an adapter that has them and by no other;
the `denied` card is Codex's, and no rule needs it. The adapter's own number of a
request, and "an answer is written only when its reply can name one call", are
JSON-RPC's. A prompt's evidence on a harness that does not echo (the reply to the
prompt's call, and no live update; one prompt outstanding at a time) is
[delivery.md](delivery.md) section 5, with the question it leaves for the user.

**What each word names.** A request's identity in the record is the `seq` of its
`request` row (5.5). The harness's own id is not one: it is used again across launches,
and nothing says it is not used again within one. **Across the adapter's boundary a
request has one name, the adapter's own number of it** (`Asked.instance`: 1,
2, … in the order the adapter reported them, for its own life, which is one
generation's). The core keeps that number with the open request and finds its row by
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
row `possibly_issued`, commits, and only then gives the write to the harness; with none
there is no mark. An adapter writes for every answer it
can address (the `denied` card's too), so no write means no attempt. The adapter logs
why, and the outcome is "not written", `cannot_read`: the word 3.2 has for a request
this sidecar cannot carry out as it is given, read here of a reply it cannot address.
No word is added, on the wire or to the adapter's two, and neither of the two is said.
The row stays `accepted`. The delivery goes by [delivery.md](delivery.md) row 14a (B4:
an attempt recorded and known not made): `waiting` again, counted `not_made`, with the
attempt of (agent, generation) kept, so row 7 never hands it to this generation again.
A later generation has another harness, and this one's requests end with it: at the
harness's end or a close the answer is `moot` (row 9) and was never written. Neither
request is moved: both stay open with no answer written, each holds or not by its own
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
answer marked (`possibly_issued`) that has no outcome; or settled. It is
settled once, its `settled` row says how, and **an answer marked for it gets its one
outcome in the step that settles it**:

| The core is told | Open, no answer marked | Open, an answer marked | Settled |
|---|---|---|---|
| `Written`: the answer's write is done | — | No reply is to come: the answer `done`, `Answered`; the request `settled` `answered`. One is to come: nothing | Nothing |
| `Resolved` | `settled` `withdrawn` | The answer: `done`, `Answered`. The request: `settled` `answered` | Logged, nothing |
| `AnswerRefused` | Logged, nothing | The answer: `refused`. The request: `settled` `withdrawn` | Logged, nothing |
| Its limit (a request that has one) | `settled` `withdrawn` | Nothing: the word that ends it is still to come | Nothing |
| The harness's death; a close | `settled` `gone` | The answer: "in doubt" (`gone`). The request: `settled` `gone` | Nothing |

`done`, `Answered`, says: the answer's exchange with the harness is complete, or the
harness said that its request is over. "In doubt" (`gone`) says: the answer was
marked, and the harness went before either. Neither says what the harness did with
the answer. A request
is not settled by its turn's end, and nothing moves a settled request or an answer
that has its outcome: a `serverRequest/resolved` that Codex sends after an approval
was answered finds the request settled, and is logged.

**Removed by decision 169**, from what commits 1 to 3 built: the words `Proved` and
`Unproved`; the second table, of an answer "in doubt" whose request was settled, with
the core's memory of such answers and the proof that came late; "in doubt" (`no_echo`)
for an answer, and with it the value `no_echo`, which nothing else writes (4.4); the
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
| 3a | Only if Codex sends it: `serverRequest/resolved` of the question, then or later | `Resolved` | `settled` `withdrawn`: by its own frame, not by the end. The span ends: `idle`, `free` | An answer that arrives after it: `{"not_written":"request_ended"}`, `moot`, "not delivered: the request has ended" |
| 4 | Otherwise an answer is read, in that turn or after it; the mark; the result is written, and the write is done | — | `settled` `answered`. The span ends | `{"done":"answered"}`, `effect`, "answered" with what he chose |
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
  thing: they are the version-1 door of 3.2, written by this project, not a record of a
  harness.)
- **The binary comes from the environment** (`CODEX_BIN`, else `codex` on `PATH`) and
  its version from the handshake. The cases are `#[ignore]`: `cargo test --workspace`
  lists them and runs none. Run: `CODEX_BIN=<path> cargo test -p workriver-sidecar
  --test codex_real -- --ignored`. That verifies: each case's points against its
  version's list, and **a version with no list fails**. `--collect` reports instead and
  prints the list as the version gave it, and ends as collected, never as passed.
- **No CI until after the cutover to main** (decision 168). Until then the cases are run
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
behaviour for a generation whose harness reported another version than the measured
one. **The user removed it on 2026-12-06** («去掉»), with the proof of an answer that it
mostly guarded (decision 169). What stood behind it, and what each needs now:

| Was gated | Now | Does it need a version |
|---|---|---|
| `answers`: before the adapter said that an answer was proved | Gone with the proof. An answer's record is workriver's own act and Codex's own word (rule E) | Nothing is left |
| `marker`: the second marker of a session, `CODEX_THREAD_ID` (decision 96; M5) | Named for every session | **No.** The value compared is the session's id, which only that thread has. A version that drops or renames the variable gives no process the value, and nothing is found. One that puts another value under the name matches no session, and nothing is found. A wrong match would need a foreign process that carries this thread's id under this name |
| `feature`: the read of the feature list (decision 165; F0) | Made at every start | **No.** The read asks for one entry by its name; no entry, an error and a reply of another shape are "cannot tell", which the table of that part has. An entry that stays and no longer decides whether a request comes would make a reminder wrong, and a run of F0 shows it |
| `processId` as the command's process id (M6) | Never mapped | Nothing is left |

So **`measured`, `RESTS_ON`, `src/adapter/codex/VERSION` and the test that computed
it are removed, and the version leaves `second_marker` at every asker** ("The
removal"). The version is what the handshake's `userAgent` gives: recorded in the
`launch` row and in `runs_version`, shown, and read by no rule.

**What tells of a changed Codex is a run of the use cases against it** (rule M): a
point whose verdict differs from the list fails the run and is a finding, and the
adapter is changed for it or the list corrected. Between an update of Codex and that
run nothing has compared the new version with anything (decision 168: by hand until
there is a CI), and the adapter does on it what it does on 0.174.0.

**How commits 5 to 7 are tested.** A Real case of the product runs on the installed
binary; a version with no list fails the whole run, by M.

##### The command's process (decision 97)

Decision 97: a `tool` row keeps the command's process id when the harness gives one, and
a crash sweep also takes the session of each recorded command process. 4.3 expected
Codex's `processId` to be that id. **M6, ten runs** (five commands that ran at once, five
after an approval), each command reporting its own pid and its shell's, the system's
table read beside it: `processId` was in every run a small number that named neither.
After an approval it was null at `item/started` and present at `item/completed`; the
approval request carries none. What the number is was not established (it was not looked
for in Codex's source).

**So for a Codex agent no `tool` row has a `pid`, and decision 97's tie ties nothing.**
The fields `pid`, `start`, `sid` and `leader` stay in the file's format (they are
optional, 4.3, and N3 may have a harness that gives one); the Codex adapter writes none.
What still finds what a Codex command left, after a crash:

| The tie | Shown by | Finds | Does not find |
|---|---|---|---|
| workriver's marker in the tool's environment (5.1, 6.2) | M19: the five reach the tool, at a start and at a resume | A command and whatever it started that kept its environment | The tool's shell itself where the system withholds its environment (macOS, N2.0); a process that cleared its environment |
| `CODEX_THREAD_ID` equal to the session (decision 96) | M5 | The same processes, by a second name | The same |
| The parent walk and the harness's session, while the harness lives (6.1) | N2.0, N2.3 | At an ordinary close: everything under the harness | Nothing after a crash: the harness is gone |

What decision 97 was to add, and what is therefore not found for Codex: after a crash
of the sidecar, a process in a command shell's session that carries neither marker
readably. It is not listed and not ended by workriver; it is ended by hand or by a
restart of the machine, as decision 97's own text says of what is left.

**Nothing replaces the tie in N2.4.** One replacement exists and is turned down for
now: at each command item's start the sidecar would read the system's table for the
processes then under the harness and record their sessions. It names no process by a
frame (several commands can run at once, and the frame comes before or after the
process exists: not measured), so it would record "what was under the harness at about
that time", a looser tie than the one decided, with a new read at every command. The
loss is told to the user and the choice is his: OPEN 25.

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
| What shows an answer was taken (Q3) | A frame after the answer that names the request or its item, absent from the control | **None.** Only `resolved`, which the control has too. The answer was in the call's output to the model, which no client reads | Nothing claims it (decision 169): the record of a question's answer says that it was written and that Codex then closed the request, as for any answer. M8 shows why nothing more could be said: `resolved` and a completed turn also followed an error reply |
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

**The asynchronous question is not a request** (5.5): a message in the agent's output,
answered, if at all, by a message to the agent. N2.4 builds nothing for it. OPEN 21.

#### Whether the question feature is on, read at an agent's start

The user's decision 165 («workriver能检测到设置？ 启动的时候可以检测一下加个提醒»): when a
Codex agent starts, workriver detects whether Codex's question feature is on, and
reminds the user when it is not. Decision 164 stands: workriver sets nothing of that
feature.

**What F0 showed** (0.174.0; ten runs planned, eight made; each on a fresh app-server
in a temporary `CODEX_HOME`, with Q0's script):

| Run | Where the feature was set | `experimentalFeature/list` with the thread's id: `enabled` | The question's request |
|---|---|---|---|
| 1 | The user's file: `true` | true | Came |
| 2 | The user's file: `false` | false | Did not: "unavailable in Default mode", the turn completed |
| 3 | Nowhere | false | Did not, the same |
| 4 | The user's file: `true`; the thread resumed | true | Came |
| 5 | The user's file: `false`; resumed | false | Did not |
| 6, 7 | A profile selected in the user's file | **Not run**: 0.174.0 refuses such a file (5.1). Baseline only | |
| 8 | The user's file `false`, the project's file `true` | true | Came |
| 9 | The user's file `true`, the project's file `false` | false | Did not |
| 10 | Nowhere in a file; `true` in the thread's own configuration | true | Came |

- **The entry's name** is `default_mode_request_user_input`. Its `enabled`, read with
  the thread's id after the thread's reply, was true exactly in the runs where the
  request reached the client, and there are runs of both kinds.
- **The read must name the thread.** Without a thread's id the list gave the user
  file's value, also where the project's file or the thread's configuration had changed
  it (runs 8, 9, 10).
- **Pages.** By default the list was one page. With a small `limit` the entry was on a
  later page with the same value: a continuation is a call with the cursor and the
  thread's id again.
- **`config/read` is never the product's.** The made-up value put where a user's secret
  would be (an MCP server's environment) was in `config/read`'s reply and in no reply
  of the list. `config/read` gives the whole configuration and the file keeps every
  reply (4.1), so the product does not call it, nor `configRequirements/read`.
- **Not shown**: a managed requirement (none can be made in a temporary directory); a
  profile (refused); a feature changed while the app-server runs
  (`experimentalFeature/enablement/set`: not called, and the product writes none).

**What is built, by the two rules.**

- **By C, the adapter says it and the core records it, by an entry that exists**: the
  facts of `read`, and of them `Fact::Notice {text, level, show}`. The core writes the
  `notice` row and, where `show` is true, sends the `notice` frame (4.3, 3.3), as it
  does for every notice. **Nothing is added for it**: no fact, no event kind, no field
  of `Up`, of the `launch` row, of `state` or of `hello`, no frame, no column of the
  agent's row, nothing of the daemon's.
- **The read is not on the way to "up".** The adapter writes the first call after the
  reply to `thread/start` or `thread/resume` that gave `Up`, as a call of its own with
  its own id. `Up`, the first `state`, a prompt and its echo wait for nothing of it. A
  reply that never comes gives no word, and nothing stands in for it (decision 87: no
  clock is put on it). Every generation's start reads once, a resume as a new thread
  does: the configuration is the user's and may have changed between two starts.
- **The list is read to the entry, or to its end.** The first call has the thread's
  id and neither cursor nor `limit`. A reply that has the entry ends the read. A reply
  without it that gives `nextCursor` is followed by one more call, with that cursor,
  the thread's id and a new id. A reply without the entry and without `nextCursor` is
  the list's end: "cannot tell".
- **A close waits for nothing of it.** A close read while a call of the read has no
  reply goes as 6.1 has it, and no row of this is written.

| What the adapter has | It says | Recorded, and sent |
|---|---|---|
| The entry, `enabled` false | `Notice`, `level` `warning`, `show` true: **the reminder** | A `notice` row; the `notice` frame to the daemon |
| The entry, `enabled` true | `Notice`, `level` `info`, `show` false | A `notice` row in the file, and no frame |
| **Cannot tell**: an error reply, to the first call or to a later one; the list's end with no entry of the name; a reply of another shape | `Notice`, `level` `info`, `show` false, saying which of these it was | A `notice` row in the file, and no frame |
| A call with no reply read | Nothing | Nothing. The call the adapter wrote is in no row (the file keeps what the harness sent, 4.1) |

**What the file keeps of the read**: each reply to the list, whole (4.1): the name of
every feature of Codex and whether it is on for that thread, and nothing else of the
user's configuration (F0's made-up value was in none).

The notices' texts are commit 5's **[two-way]**; what each must say is fixed here. The
reminder says what Codex reported and nothing more: that Codex's own list gives its
question feature as off for this agent's thread, with the feature's name. **It does
not say** where the value is set or by whom (the list gives a value and not its layer).
"Cannot tell" says that it could not be read and why (the reply's error, as it came;
no entry of that name), and says nothing of on or off. The level `info` is new as a
value (the merged code writes `error`, `warning` and `stderr`); a reader that does not
know it draws a quiet line ([page.md](page.md) 5.3).

**What the user gets from N2.4, stated as it is.** A `notice` is a line in the agent's
own output ([page.md](page.md) 5.3: a quiet line, amber where `level` says so). The
daemon does nothing with a `notice` frame today ([runtime.md](runtime.md) 12.3's S8
row: "nothing of `agent`"), so the reminder is not under "needs you", is no message to
the user, and is seen by one who opens that agent's place. Its text is English in
every language of the page ([page.md](page.md) section 12: a `notice` is not
translated). Whether that is reminder enough, where else it is shown, and its sentence
in the page's three languages are the page's ("Not in N2.4").

**Turned down**: a field of `Up` and of the `launch` row. A read written after the
thread's reply cannot be in a fact given at that reply, and holding `Up` back for it
would make every start wait on one more call. To reach the daemon as a field it would
also need one in `state` and `hello` and a column of the agent's row, for a value
nothing but a reminder reads.

**In which commit.** Commit 5: the calls and the notices, in `session` (about 60 lines
of source), and cases F1 to F4.

#### The commits

Each leaves `cargo test --workspace` green on macOS, the whole workspace: a commit that
changes a name or a type another crate uses changes that use too. Names of files, types
and functions are **[two-way]**. A commit corrects the sentences of this file that it
makes untrue. Lines are estimates: source, then tests.

| # | Where (`crates/workriver-sidecar` unless said) | Adds | Deletes | Cases | Lines |
|---|---|---|---|---|---|
| 1 | `src/adapter.rs`, `src/core/facts.rs`, `src/core/mod.rs`, `src/testing.rs`; `tests/core.rs`, `tests/invariants.rs`; `crates/workriver/tests/sidecar_delivery.rs` and `crates/workriver/tests/consumer.rs` | **Merged. The core settles by the adapter's word alone**, with no inference of its own. (As merged it has four words and two tables; the removal leaves the two words and the one table of rule E.) `Asked.instance`, the adapter's number of a request: kept by the core with the request, given back to the adapter with the answer (a field of `HarnessRequest`, which gets no `seq`), and carried by every word, each found by it. The set of the requests owed a `resolved`, per harness's id, as one type beside the trait, used by the fake; the same type says whether a reply of an id can name one call, and the fake writes no answer line when it cannot. **The core asks the adapter for an answer's write before the mark** (the order `stop` has): no write is "not written", `cannot_read`, with no mark and the request not noted answered. `Fact::Withdrawn` renamed `Fact::AnswerRefused`, the fake's line with it. **In the fake, the harness's id (`req`) and the adapter's number (`instance`) are two fields and neither stands for the other; no line has a `seq`**: the fake adapter numbers the `request` lines it reads; its answer line carries both; the parser reads `instance`, and never `req`, from the refusal, and `req`, and never `instance`, from `resolved`, which goes through the set. At least one case of each crate uses a request whose `req` and `instance` differ in value, so that a line read by the wrong one fails | `Fact::ItemStarted` and its arm (**not `ModelOutput`**); `Open.resolved`; the core's two inferences from a turn's end; the fake's line `item` | K1 to K6, as they then were | 100 − 90; 350 |
| 2 | `src/adapter.rs`, `src/core/` (`mod.rs`, `facts.rs`), `src/host/mod.rs` (the timer), `src/testing.rs`; `tests/core.rs`, `tests/invariants.rs`, `tests/process.rs` | **A request that holds nothing, and a limit.** `Asked.holds` and `Asked.expires` (a duration). The predicate of rule C in its fourth place (a request that arrives after a refusal with `after_turn`); the other three read it from commit 1. `Timer::Request(seq)`; the `request` row's `expires` (the row's `at` plus the limit: `at` is a text the loop gives the core with each input, so the core adds a duration to a time it was given and still reads no clock); the limit's row of the table. The fake's `request` line takes `holds` and `expires_ms`; the model of the invariants test makes such requests, and its invariants `busy`, `take` and `span` read the predicate | Nothing | H1 to H8 | 160; 450 |
| 3 | `src/adapter.rs` becomes `src/adapter/mod.rs`; `src/launch.rs`, `src/core/`, `src/file.rs` (one read), `src/host/` (`mod.rs`, `harness.rs`, `input.rs`), `src/testing.rs`; `tests/core.rs`, `tests/process.rs`; **`crates/workriver`: every literal of the sidecar's `Launch`** (`src/agents/sidecars/files.rs`, and any merged by then) | **What crosses, beyond requests** (the entries of rule C). `Fact::Up.guide` (the hash of the guide a new session was given, none for a resumed one); `Adapter::prompt` takes the guide to put first, when the core asks for it; the core keeps the session's guide (from `Up`, else, for the session its launch resumes, from the one read of the file at its start: the last `launch` or confirmed `prompt` row of that session that has one, read newest first over the three kinds' index and no further back than that answer) and writes `guide` in the `launch` and `prompt` rows; an echo of a prompt that carried it makes it the session's. `Launch.guide` (`{hash, text}`, optional: absent, nothing is given and no row has one). `Fact::TurnEnded.diff`; `usage` and `diff` written in the `turn` row: the span's last harness turn's, when that turn reported its end, and none when it did not (rule C: never an earlier one's). **The environment**: built once by the host, used for the harness's start and given to the function that makes the adapter (`Make` takes the launch and it). **`Adapter::waits`**, and the core's call of it at `more`. **`Adapter::leave`**, called by the core when it reads a close, its bytes given with the effect that ends the harness (**the seam with N2.3**) and written as "`leave`, bounded" says below. `adapter::make(harness, …)` and `adapter::second_marker`, the table, empty. (As merged, `second_marker` also took the version at every asker; the removal takes it out.) The product's function still names nothing (commit 7 gives it the table); the tests' function names a marker, which is what S2 and S3 are driven with | Nothing | G1 to G4, L1 to L3, C1, C2, S2, S3 | 300; 450 |
| 4 | `tests/codex/` (support), `tests/codex_real.rs`, `src/adapter/codex/VERSION`; `Cargo.toml` (dev) | **Merged. The use cases; no adapter.** The scripted Responses stream (`tests/codex/stream.rs`: a local HTTP server of the tests that plays a case's script and keeps, in memory, every request it was sent: its receiving end is what a case reads to know what the model was given); a JSON-RPC client of the tests over the real binary's pipes; a role of the tests' binary that is a stdio MCP server; the temporary `HOME` and `CODEX_HOME`; points, verdicts and the one window (`point.rs`); the list by version (`expected.rs`); the guard that every checked point can fail. **Cases M1 to M21, Q0 to Q4 and F0.** Nothing is written to the repository by a run | Nothing | M1 to M21, Q0 to Q4, F0 | 0; 4,960 as merged |
| R | "The removal", below: the sidecar crate's `adapter/mod.rs`, `core/`, `protocol.rs`, `testing.rs`, `adapter/codex/VERSION` and tests; `crates/workriver`: the askers of a second marker, and the tests that write the fake's lines | **The removal (decision 169), before commit 6.** Rule E's one table as `Core::resolved` and one function for a refusal: an answer is `done`, `Answered`, and its request settled `answered`, in one step, at `Written` when no reply is to come, or at `Resolved`; `Input::Written` and the adapter's word of the answer's shape are added | `Fact::Proved`, `Fact::Unproved`, the core's `Word` and `word`, the set of answers "in doubt" and the late proof, `Doubt::NoEcho`, the state "resolved, an answer written, holds nothing", the version at every asker of a second marker, `VERSION` | K1 to K6, H3, H7, H8, S1 to S3, as they read now | 30 − 150; 150 − 350 |
| 5 | `src/adapter/codex/` (`mod.rs`, `wire.rs`, `session.rs`, `turns.rs`, `items.rs`, `quota.rs`); `tests/codex.rs` (Lines); `tests/codex_real.rs` and `tests/codex/` (the Real cases of the adapter, and their rig) | **The adapter without requests**: 5.1 to 5.4, 5.8 and 8.2's facts. `wire`: our calls' ids and their replies, the encoding. `session`: the handshake, `thread/resume` and its fall back to `thread/start`, **an error reply to `thread/start` as the launch's failure with Codex's own message as its reason** (5.1), the mode's three parameters, **the tool shell's environment from the value the adapter was made with**, the marker forwarded to stdio MCP servers (6.2), the guide, and **the read of the feature list and its notices** ("Whether the question feature is on"). Nothing reads the version ("The version"). `turns`: `turn/start` with the action id, the echo and nothing else as its confirmation, the harness turn named once per id by whichever frame is first, `ModelOutput`, the interrupt and its two replies, the end with the last usage and diff. `items`: items to `message` (an asynchronous question among them, as the message it is), `reasoning`, `tool` (**no `pid`**: "The command's process"), deltas joined, `other`. `quota`: `Quota` at the usage error, the reads and `QuotaBack` (8.2's table: the adapter's timers, and `waits`). `models(path)`: the one exchange of 5.8, bounded; its caller is N2.6's. **The rig for Real cases of the product**: the tests' support runs the Codex adapter with the real core over the real binary's pipes, against the scripted stream, the adapter made directly (the table has no entry until commit 7) | Nothing | T1 to T10, F1 to F4 | 950; 900 |
| 6 | `src/adapter/codex/` (`requests.rs`); `tests/codex.rs`, `tests/codex_real.rs` | **Requests** (5.5): the three approvals with their options as the request lists them and their ids, the diff copied from the item; a question as a `form`, `holds` true, one whose frame says secret refused; the six kinds refused, each with its own reply, an `other` row and a notice; **the adapter's part of rule E**: each of these answers is a reply, with none to come, so the core settles it at its write; `Resolved` at a `serverRequest/resolved` that names one request, by the set of commit 1 (it ends a request nobody answered); nothing said of a request at an item's end or a turn's end. It keeps, per request, its number, the harness's id and whether a reply was written, and nothing of the item, the turn or the option | Nothing | A1, A2, A5, A8, A10, A11, the two tables of 5.5, R1 to R3, Q5 to Q7 | 250; 600 |
| 7 | `src/adapter/codex/` (`denied.rs`, `mod.rs`), `src/adapter/mod.rs` (the table's one entry); `crates/workriver`: the line where the runtime is made; `tests/codex.rs`, `tests/codex_real.rs` | **`auto`**: the `denied` request (holds nothing, 1 minute, one option), its answer as our call, with a reply to come, `Resolved` at the reply `{}`, `AnswerRefused` at an error, a timed-out review as a notice. `second_marker`: `CODEX_THREAD_ID` and the session (M5). The table's entry `codex`. The tests' binary gets the role "the sidecar's loop with the table's adapter", and **the whole sidecar is run on the real binary** (X1 to X5). The Live cases | Nothing | D1 to D5, S1, X1 to X5, V1 to V4 | 250; 450 |

About 2,000 lines of source in all; commits 1 to 4 are merged. Of what is left the
removal comes first, and commit 5 is the large one. None waits for an answer of the
user's.

**The removal, as a list for its implementer** (decision 169; one commit, the whole
workspace green). It changes no frame's shape, no row's format and nothing of the
delivery module: the daemon reads the same `outcome` and `pending_settled` as before,
and gets `{"done":"answered"}` at another moment.

*Goes, in `crates/workriver-sidecar`:*

- `src/adapter/mod.rs`: `Fact::Proved` and `Fact::Unproved`; the `version` parameter of
  `Adapter::second_marker` and of `adapter::second_marker` (harness and session are
  left).
- `src/core/facts.rs`: the enum `Word` and `Core::word`. `Core::resolved` becomes the
  table's row: with an answer marked, that answer's outcome `done`, `Answered`, and
  `settle(Answered)`; with none, `settle(Withdrawn)` as now. Its branch that sets
  `holds` false and leaves the request open goes. One function for
  `Fact::AnswerRefused`: with an answer marked, `refused` and `settle(Withdrawn)`;
  otherwise a log line.
- `src/core/mod.rs`: the field `doubted` and its insert in `settle_all`; the `doubt`
  parameter of `settle_all` (it is `Gone` at both callers); the version in
  `Core::second_marker`.
- `src/protocol.rs`: `Doubt::NoEcho` (`{"in_doubt":"gone"}` is the one value left, its
  shape unchanged; nothing but tests ever wrote the other). The doc of
  `Done::Answered` says what it now means: the answer's exchange with the harness is
  complete, or the harness said its request is over.
- `src/testing.rs`: the fake's lines `proved` and `unproved`; the scripted process
  no longer writes `proved` after an answer line (a reply-shaped answer is settled by
  its write); the fake's `second_marker` loses the version.
- `src/adapter/codex/VERSION`: the file. Nothing reads it.
- `tests/core.rs`: K1, K2, K4, K5, H3, H7 and H8 rewritten to their rows above; every
  assertion of `Doubt::NoEcho`; the version in the call of `adapter::second_marker`.
  `tests/invariants.rs`: the model's `proved` and `unproved`, and
  `check_answer_evidence` to K6's invariant. `tests/frames.rs` and
  `tests/__fixtures__/frames/to_daemon/outcome_no_echo.json`: the fixture and its case.

*Goes, in `crates/workriver`:*

- The version at every asker of a second marker: `Runtime::second_marker` (the trait
  in `agents/runtime.rs`, its implementation in `agents/sidecars/mod.rs`, the function
  the runtime is made with, the tests' runtimes in `tests/node/daemon.rs` and
  `tests/process.rs`); the list in `agents/mod.rs`, which no longer hands on
  `runs_version` and whose key loses it; the sweep's hand-on of the swept generation's
  version. `Launched.version` stays what the row has and is read by no rule. S2 and S3
  lose their version histories.
- The fake's lines written by hand: `tests/sidecar_delivery.rs` (`row_13`, and the
  random driver, which writes nothing where it wrote `proved`: the answer's own
  `outcome` follows its write) and `tests/consumer.rs` (`row_13_an_answer_the_harness_took_is_effect`,
  renamed for what it now shows, and the random play). No source file of `delivery`,
  `inputs` or `agents/seam.rs` changes: `How::InDoubt` is mapped whole, and
  `Settled::Answered` still gives `already_answered`.

*Added: the one thing the rule needs that the code does not have* (the reviewer's
point, the mark and the write done kept apart; and the user's requirement that
nothing wait for a frame ACP does not send):

- `Adapter::answer` says, with the write, whether a reply to it is to come (its
  return value; the fake has both shapes). The core keeps it with the open request's
  answer.
- `Input::Written {action}`: `host/input.rs`, the thread that writes the harness's
  input, reports each queued write that names an action when it has written it whole
  (a callback beside `failed`; `host/mod.rs` makes it an input, as it makes
  `InputBroken` of the other). The loop's own `Harness::write` only queues and its
  return says nothing of the write. A write dropped from the queue (the fence of a
  close, a failed pipe, the harness's end) reports nothing. The
  core's one function for it: the action is an answer marked, without outcome, with
  no reply to come: `done`, `Answered`, and `settle(Answered)`; anything else:
  nothing.

*Tests added, so that the removal is held:*

- **K2**: an answer is `done`, `Answered`, at `Written` and not in the step of its
  mark, and that is the same after an item that completed or was declined and after a
  turn that ended `completed` or `interrupted`. Turns red when the outcome is recorded
  before the write is done, or depends on anything read after it.
- **K3**: the mark alone, then the harness's death: "in doubt" (`gone`).
- **K3a**: bytes queued and not written, then the harness's or the sidecar's death:
  no `Written`, the mark alone, `unknown`. Turns red when `Written` is given at the
  queueing.
- **K4**: nothing after a close turns "in doubt" into `done`, and no request gets a
  second `settled` row.
- **K6**: the invariant over random histories: `done`, `Answered`, only in a step of
  `Written` for it or of a `Resolved` of its own request, never in the step of the mark.
- **Daemon side**, in `tests/sidecar_delivery.rs` over the fake: an answer written,
  with no further line of the harness: the delivery is `effect` and the approval's row
  `answered`; an answer marked, then the harness's death before the write is done:
  `unknown`, the request `gone`; and the two cases "the last request, across the
  layers" of the product cases.

Commit 5, which is being built, is built without `measured`; what its branch already
has of it goes there, before its merge.

**One case to add** (listed here, not written; a use case on the real binary with the
scripted stream). The others that stood here (Y1 to Y6 and Y8) each widened what an
answer's record might claim, and went with decision 169.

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
maintained, in the workspace already as the daemon's), and `regex` and `sha2`, for the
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
point's verdict). The second column is what the case is given; the third is the
verdicts, in the list's words; the fourth is what in this file rests on them. A use
case tests no code of the product, so it has no change that turns it red: its guard is
`every_case_can_fail`.

| # | Given | 0.174.0 | What rests on it |
|---|---|---|---|
| M1 | The handshake with and without `experimentalApi`; `thread/start` and `thread/resume` with `excludeTurns`, in both modes; a command sent for approval | Found: `userAgent` gives the version; a start and a resume give the thread, its model and the mode asked for, and no turns. **Found with `experimentalApi` true and false alike: `availableDecisions`**, the same three | 5.1 (corrected), T1, A1 |
| M2 | 20 turns; then a `turn/start` while a turn runs | Found: always the reply, then `turn/started`, then the echo; the echo 17 to 167 ms after the write (a scripted stream: Codex's own share). Found: the second start's reply names the running turn and no second `turn/started` comes | 5.2, 5.3, T2, T4. The times are what decision 149's 30 s hint is set against; nothing is built on them |
| M3 | A streamed item of each kind that streams | Found, byte for byte: agent message, reasoning summary, reasoning text, plan. **Command output: the completed item holds the deltas in order, and begins with a chunk that came in no delta.** File change output: not triggered (baseline only) | Decision 99's premise holds for what it was for (the completed item is the whole). 4.1 states the limit for command output |
| M4 | A made-up token in the tool shell's environment at a start and a resume | **Not found**, three points: in neither reply, and in no frame of the resumed app-server | 4.1's sentence. OPEN 16 is not asked |
| M5 | A tool that writes `$CODEX_THREAD_ID`, at a start and after a restart and a resume; the system's read of the same process | Found, both times, by both reads | Decision 96 is in effect, on every version ("The version"): S1, the table's entry |
| M6 | Ten commands, five at once and five after an approval, each writing its own pid and its shell's | **Not found, ten of ten**: `processId` names neither the shell nor the command. Null at `item/started` after an approval | "The command's process": no `pid`; OPEN 25 |
| M7 | Two stdio MCP servers of the user's configuration, the marker forwarded to one by the start's configuration; a start and a resume | Found for the forwarded one, not found for the other, at both, by the server's report and by the system's read | 6.2's sentence |
| M8 | An error reply to each request a client can provoke: a question; an MCP form (a decline, and an error); a tool the client registered | Found: the model is given `{"answers":{}}`; the form's server gets a decline both times; the tool's item fails; **the turn completes each time**. `resolved` once before the end: found for the question and the form, **unknown** for the tool. The other four kinds: not provoked, no point | 5.5 "Refused"; R1, R2 |
| M9 | One model step with two commands that need approval | Found: both arrive before either is answered; two ids, two items; each `resolved` names its own | 5.5; A8 |
| M10 | Developer instructions at a start and at a resume; a `turn/start` whose text is a guide and then a delivery, after each | Found: the start's instructions reach the model; the user message is the text, whole, once, after a start and after a resume. **Not found: a resume's instructions reach the model** | 5.1's way to give a resumed session its guide; T8, X3 |
| M11 | Every frame of a full run | Found: the largest, a reply to `experimentalFeature/list`, 35,885 bytes, against the line reader's 64 MiB | 4.1's bound |
| M12 | The model's stream answers 429 `usage_limit_reached`; then `account/rateLimits/read` with no account | Found: the echo, then an error classed `usageLimitExceeded`, the turn `failed`. Found: the read is refused without an account | 8.2; T7, T10 |
| M13 | A command approval, answered once with each option offered | Found: exactly `accept`, the amendment, `cancel` are offered. `accept` and the amendment: the item `completed` with the command's own output, the turn `completed`. `cancel`: the item `declined`, no output, the turn `interrupted`. `decline`, `acceptForSession`: not triggered (not offered; baseline only) | 5.5: the options a command's card offers, and that `cancel` stops the turn; A1, A2. Nothing is said of an answer from how its item ended |
| M14 | A file approval under a read-only sandbox: the four options | Found, all four. Accepted: the item's changes name the file with its content, and it is on disk. `decline`: `declined`, not written, the turn `completed`. `cancel`: no `item/completed`, not written, the turn `interrupted` | 5.5: a file's four options; A2, A11 |
| M15 | A permissions approval (the feature `request_permissions_tool` set): a grant for the turn, for the session, a denial | Found, all three: `resolved` once, the turn `completed`, no item. The model's next input has exactly the grant and its scope, or none | 5.5: the three options and the answer's shape; A2 |
| M16 | A command that needs the network under the sandbox (a listener of the test on 127.0.0.1), and the same with full access | `applyNetworkPolicyAmendment` offered: not triggered (baseline only). Found: with no request the sandbox kept the command off the network (exit 7, no connection), and the same command with full access reached the listener | `amend_network` keeps its id; its answer is written and recorded as any other |
| M17 | An approval of each kind left unanswered through one window, and through a steer of its turn | **Unknown**, six points: none ended. The steer was answered with the running turn's id | 5.5: what is said of an unanswered request. Nothing is built on it |
| M18 | An `accept` and an interrupt written back to back, both orders, eight runs each | Found, 32 points: in every run `resolved` once before the turn's end, and the item ended `declined` or `failed`, the turn `interrupted`. **One race: a command's `accept`** | 5.5: `resolved` says the request is over and not that the answer was taken, which is why no record claims it (decision 169); A5 |
| M19 | A configuration that drops `WORKRIVER_*` and replaces the PATH; the five set at a start and at a resume; a control with nothing set | Found: the five reach the tool, both times; in the control the four are empty. Codex puts a folder of its own before the PATH given | 5.1; T1, C1's reason, X1, X3 |
| M20 | A scripted reviewer denies a command; `thread/approveGuardianDeniedAction` with the assessment built as the terminal builds it; again; with the notice's body unchanged; for an unknown thread | Found, seven points: `{}` both times; the model's next input has one consent after one call and two after two; the unchanged body refused ("unknown variant `unifiedExec`"); an unknown thread refused | 5.5's card; D1 to D4, X5 |
| M21 | A review that times out (its limit 1 s in the temporary configuration) | Found: `timedOut`, the command's item `failed`, no request, the turn `completed` | D5 |
| Q0 | The model calls each question tool, the feature not set; the asynchronous one also with it set | Found, three points: no request for either; the first is told it is unavailable; the second is accepted and gives the `agentMessage`, with the feature or without | "A model's question"; OPEN 18's fact (the default is off); OPEN 21 |
| Q1 | The feature set; a question with choices, one with none, a secret one, a blocking one | Found: with choices, the fields as the call gave them, `isOther` true, `isBlocking` false. No choices, and blocking: not triggered (baseline only). **Not found: `is_secret` carried** | Q5, R3; OPEN 23 |
| Q2 | A question, with a command and a message to follow, left unanswered | **Unknown**: within the window no further request to the model and no end of the turn | Nothing is built on it. `holds: true` is a choice (rule C); Y7 |
| Q3 | The same, answered (three runs); the control ended by an interrupt | Found: the further command ran in each answered run, and not in the control. **Not found: a frame, beside `resolved`, that names the answered request or its item** | That no record says the model has the answer; Q6 |
| Q4 | A question still open when its turn completed, answered then | **Unknown**, two points: no turn completed with its question open | Nothing is built on it |
| F0 | Ten runs that set the question feature in different places, each reading the feature list with the thread's id and then asking a question | Found in the eight runs made (the table of "Whether the question feature is on"); runs 6 and 7 not triggered (baseline only) | F1 to F4 and the read in commit 5 |

Not a point of any case, and written here so that it is not lost: every start of the
app-server sends `remoteControl/status/changed` with the machine's host name, and
`installationId` is a random id per `CODEX_HOME`. Both are in the frames the product
keeps whole (4.1): the agent's file is local, mode 700 and never synced.

**The cases that hold the product.** **Needs**: Core, Lines, Real or Live ("What follows from M"). A Real case names the use case whose given it runs under: the same script and temporary configuration, with the product's adapter in the place of the tests' client. **Turns
red**: the change to the product that the case must catch; each is made by hand once
before the commit is delivered, and the case seen red.

| # | Needs | The case | Holds | Turns red |
|---|---|---|---|---|
| K1 | Core | Each cell of rule E's table: `Written` (for an answer with no reply to come, and for one with a reply to come), each of the two words, the limit, and the harness's death, in each condition of the request | The outcome and the `settled` row of that cell; nothing but a log line in the others | A word about a settled request moves something; an answer whose exchange is complete left without an outcome; `Written` settling an answer whose reply is to come |
| K2 | Core | **An answer is settled when its write is done, whatever comes after.** A reply-shaped answer is read: the mark is committed and the write is among the effects; **before `Written`** an item of the turn completes; then `Written`; then the turn ends, once `completed` and once `interrupted`; then `resolved` | **Asserted after each input apart.** Before `Written`: the mark alone, the request open, `blocked`. At `Written`: `done`, `Answered`, one `settled` row, `answered`, `pending_settled`; the hold is released (`working` while the turn runs; at its end `idle`, and `take` says `free`). After it nothing of the request or the answer moves: the `resolved` is a log line. **The same outcome whichever way the turn ended** | An outcome recorded in the step of the mark, before the write is done (the mark and the write made one); the end of a turn or of an item settling a request or an answer; an outcome that depends on how the turn ended |
| K3 | Core | **The mark and no more.** An answer is marked; the write fails (`InputBroken`), or no `Written` comes; then the harness dies. And a call-shaped answer: `Written`, no reply, the turn ends, then the harness dies | Open and without outcome until the death; then "in doubt" (`gone`) and `settled` `gone` | An answer `answered` by its mark; a call-shaped answer `answered` by its write; a request settled for want of a word |
| K3a | The sidecar's loop, the fake harness | **Queued is not written.** A harness that does not read its input, so that the pipe is full and the answer's bytes stay queued; an answer is delivered; then the harness is killed. And the same with the sidecar killed instead, then its file read by a new generation | No `Written` and no outcome while the bytes are queued: the file has the mark alone. At the harness's death: "in doubt" (`gone`), the delivery `unknown`, the request `gone`. From the file after the sidecar's death: `unknown` | `Written` given at the queueing (the loop's own return taken for the write); `answered` replayed for an answer that never left the queue |
| K4 | Core | **Nothing moves what is settled.** An answer settled by `Written`, then a `resolved` and a refusal of the same number; a request nobody answered, `resolved` twice. And an answer "in doubt" by a close, then a `resolved` of its number while the harness's lines are still read | One outcome and one `settled` row, as first written; each later word is a log line. After the close the answer stays "in doubt" (`gone`) and its request `gone` | A second outcome or a second `settled` row; a word after a close that turns "in doubt" into `done` (the removed late proof put back) |
| K5 | Core | **Which request a word names.** *Two open at once*, with different ids, answered in reverse order, each write then done. *The same harness's id again*: A (`7`) is answered and resolved; B opens with `7` and nobody answers it; a `resolved` of `7`. *Two of one id that both await a reply*: A and B are open with `7`, neither answered; an answer for B is read, then one for A; a `resolved` of `7`; then the harness dies | In the first: each answer line carries its own request's `req` and number and its own payload, and each `Written` gives `done` and `settled` `answered` to its own request alone. In the second: the `resolved` names B alone (A's was read, so one is owed), and B is `withdrawn`. In the third: no answer line is written for either and neither answer is marked: each has the outcome "not written", `cannot_read`, at once, its row `accepted`; the `resolved` names nothing and nothing is written for it; both requests stay open with no answer written and hold; a second answer read for B gets the same outcome (not `in_progress`: none was written); at the death both are `settled` `gone`, and no answer gets an outcome "in doubt". Daemon side, in `sidecar_delivery.rs` over the same fake: each answer's delivery is `waiting` again with `not_made` 1 (row 14a), a `take` of that generation is never given it again (row 7), and at the harness's end it is `moot` (row 9) | A word given to the request answered first; an answer line written while two calls of its id await a reply; such an answer marked `possibly_issued`, or ended "in doubt" at the death; its delivery handed again to the generation that reported it; a request found by the harness's id; a `resolved` given to one of two requests that are owed one |
| K6 | Core | The invariants test, with the `evidence` invariant as it now is: an answer is `done`, `Answered`, only in a step of `Written` for it (no reply to come) or of a `Resolved` of its own request, after that answer was marked, and that step writes the request's `settled` row, `answered`; a request has one `settled` row | Holds over the seeds the merged test runs | `answered` in the step of the mark; two `settled` rows of one request |
| H1 | Core | A request with `holds: false` while idle, while a turn runs, and as the first word outside a span; then a prompt. **`after_turn` in both orders**: the refusal read while such a request is open and a turn runs; and such a request arriving after the refusal was read, while the turn runs | The state, the span and its count, and `free` are what they were without it; the prompt is written; in both orders `after_turn` closes when the turn ends and not for the request; the request is in `take.open`, `pending_added` and the next `hello.pending`; its `turn` is the span it came in, or the last | The predicate dropped in any one of its places (one mutant for each, the two of `after_turn` apart) |
| H2 | Core | Such a request with a limit; the test gives the timer | `request.expires` is the row's time plus the limit; one timer was asked; at it `settled` `withdrawn` and its notice; nothing written to the harness | The timer settles nothing; or writes |
| H3 | Core | A call-shaped answer marked and written (a request with a limit), then the timer, then its reply: once `Resolved`, once refused | The timer does nothing; `answered`, or `refused` with `withdrawn` | The timer settles a request with an answer marked |
| H4 | Core | An answer read after the limit. **The instant, with the test's clock moved past it**: an answer and the timer in both orders; `hello` before any timer, the limit passed while the connection was down; and a timer given before the instant | "Not written: request ended"; one `settled` `withdrawn` and no answer line in both orders; `hello.pending` without it, and `hello` after the commit of that `settled` row, its `head` including it (the rig checks of every input that no commit follows a `hello` or a `take`, and that `hello.head` is the last `seq` committed); the early timer settles nothing and asks one timer for what is left. The loop's timer counted from the input that asked for it (`host`'s own test) | The request left open after the limit; an answer written because it was read before the timer; the timer counted from the effect; a `hello` sent before what its input settled is durable |
| H5 | Core | A limit on a request that holds; a request with a limit, and the harness dies before the timer is given; the timer given after the request settled | No timer is asked for the first (a request the harness waits on has none: 4.5); `gone` for the second and the late timer does nothing; nothing for the third | A timer for a request that holds; a late timer settling |
| H6 | Core, as processes | The fake harness opens such a request with a limit of 300 ms, connected, and again with the test's endpoint closed until after it | The `settled` row is in the file without the endpoint; the notice comes with the replay; `hello.pending` after the limit does not list it. The test waits for the row, not for a time | The limit counted by the connection |
| H7 | Core | A request that holds, an answer marked, its write done while its turn runs. **With a second request that holds open beside it** | At `Written`: `done`, `Answered`, `settled` `answered`; the state is `working` and not `blocked`, and the span ends with the turn. With the second: after the first one's `Written` the state is still `blocked` and the span stays open at the turn's end, until the second is settled | An answered request that still holds after its write; its settling releasing another request's hold |
| H8 | Core | **A refusal with `after_turn`, and an answer written: the close's histories, by the close's own rules (3.2, 6.1)**, apart from K2. (a) A request that holds is open with an answer marked and its write not yet done, a turn runs; the refusal is read. (b) The same request, its answer's write done while the turn runs, so that it is settled `answered`; then the refusal; then the turn ends. (c) The refusal read while a turn runs and nothing is open; then a request that holds arrives | (a) and (c): the close at once, as 3.2 has it for a request that holds. (b): the refusal does not close (no request the harness waits on is open), and the close comes when the turn ends. **The close settles only what is still open.** (a): the request `settled` `gone`, its answer "in doubt" (`gone`). (b): the request stays `answered` and its answer `done`, `Answered`, as they were settled; the close writes nothing of them. (c): the request `settled` `gone`; there is no answer. **No `take` is sent from the refusal on**: a refused sidecar has no binding (3.2), so nothing here says `free` | A settled request closing an `after_turn` at once; an answer left without outcome by a close; a close that writes `gone` or "in doubt" over a request and an answer already settled; a `take` from a refused sidecar |
| G1 | Core | A new session with `Launch.guide`; a resumed one whose file has that hash; one whose file has another; one with no file; a resume that came up on another session. **And the read of the file** (`file`'s own test): the guide of the session resumed with 100 and 2,000 earlier prompts of another session, and with 10 and 2,000 later output rows | `launch.guide` for the first; no guide asked for the second; the next prompt carries it and its row has `guide`, for the third, fourth and fifth; the read takes the same SQLite steps in each case and its plan sorts nothing; after its echo the following prompt carries none; **with no echo the following prompt carries it again** | The session's guide set at the write and not at the echo |
| G2 | Core | No `Launch.guide` | Nothing given, no `guide` in any row | — |
| G3 | Core | A span of two harness turns, each ended with usage and a diff. **And the second never ends**: the close, or the harness's death, ends the span | The `turn` row has the last one's of each. **With the second not ended, the row (`unknown`) has neither** | The first one's kept |
| G4 | Core | `adapter::make` of a name not in the table; `second_marker` of one | The sidecar's start fails with that reason, as the merged code fails a `make`; none | — |
| L1 | Core, as processes | A close; the fake's `leave` writes a line | The fake harness read that line and then its input's end, in that order; with the fake's `leave` empty the close is as merged | `leave` after the input is closed; `leave`'s write dropped by the fence |
| L2 | Core, as processes | **A fake harness that keeps its input open and never reads it**, its pipe full when the close comes; `leave` gives a line. And one with a write cut by the fence in its middle. **And a receiver that reads before the TERM** (`host`'s own test, a real child, the looks given by the test): a `leave` larger than the pipe, partly written; the child reads all the pipe holds; then the TERM's moment, the pipe empty. **And a close whose end began 50 ms more than the TERM's time before its effect** (the same test's way) | The close's outcome comes within the close's one deadline (6.1), by the same steps as with no `leave`; nothing queued before the fence, and no ordinary write after it, reaches the pipe; in the second, no byte of `leave` is written; in the third, the child reads nothing after the TERM's moment and then its input's end; in the fourth, the child reads no byte and then its input's end | The host waits for `leave` to be written; `leave` appended to a torn line; the write before the deadline at a look, the first write included |
| L3 | Core, as processes | A fake harness that has closed its own input before the close | The write's failure ends nothing early or late: the close goes on at once | A failed `leave` reported as a failed close |
| C1 | Core, as processes | **The environment, from the real input**: the sidecar's own process is started with a made-up agent token in its environment and a `launch.json` whose `path` is known; the fake adapter writes the value it was made with to its harness as a line; the fake harness compares that line with its own process's environment and reports, for each of the five names, `equal` or `differs`, and `PATH` whole. **It reports no other value**, so nothing the harness returned holds the token | All five `equal`; `PATH` begins with the sidecar's own directory; the token is in neither `launch.json` nor the sidecar's log, and in no row of the file: none, because neither the host nor the core wrote it and the harness sent none back. The case does not ask that a frame a harness really returned be changed (that is M4, which found none) | The adapter made from the launch alone; the launch's `path` given in the place of the final one |
| C2 | Core | **The need, from the real input**: the frame `more` given to the core, with the quota mark set and with it not set; an `ask` and an `owed` with the mark set | The fake adapter's `waits` was called once for each `more` read with the mark set, and for nothing else | The call dropped; `waits` called with no quota known |
| T1 | Real (M1's and M19's given); Lines for the failures | A start; a resume. Lines: a resume that fails; **an error reply to `thread/start`**. Real, once: a `config.toml` with `profile =` | `Up` with the session, the model, the version from `userAgent`; `guide` only for the start. **The tool's own output has the five of the value the adapter was made with**, at a start and at a resume, and the mode's three parameters are in both calls. The failed resume falls back to a new session, `resumed: false`. The refused start: `Failed`, its reason Codex's message, whole | The resume's failure taken for a failed start; the environment set at the start and not at the resume; a refused start with a reason of workriver's own in the place of Codex's |
| T2 | Lines; Real once (M2's given) | **A prompt confirmed by the echo, not by the reply**: the reply first and no echo; the echo first; both. Real: one prompt | No outcome in the first, and the harness turn is named (a stop can be handed); `done`, `Prompted`, at the echo in the others, and on the real binary | The reply gives `Echo` |
| T3 | Lines | A request given twice | One `turn/start` (already held by the core's test; here that the adapter is asked once) | — |
| T4 | Lines (shapes: M2's join) | The join: a prompt read while a turn the harness started runs | Written; its echo names the running turn; `used` at the first item of the model that starts after the echo, not one begun before it | An item begun before the echo counts |
| T5 | Lines | A stop: the reply `{}`; the reply "no active turn to interrupt"; the reply after the turn's end; the `turn/start` reply after its turn has ended | `Interrupted` for the first two; nothing runs again in the last two (the turn named once per id). On the real binary a stop is X2 | The late reply names the turn again |
| T6 | Lines | A turn with three usage notifications and two diffs; an interrupted and a failed end | The last of each in `TurnEnded`; `Interrupted`, `Failed` with the error as a notice | Usage read from `turn/completed` |
| T7 | Real (M12's given); Lines for the reads | The usage error; then the read, refused for want of an account. Lines: a read with `ordinaryUsageAllowed` `true`, `false`, null | `Quota` before the turn's end; no `QuotaBack` at a refused read; `QuotaBack` on `true` alone | `QuotaBack` from a window below 100, or from a refused read |
| T8 | Real (M10's given) | The guide put before a prompt, after a start and after a resume | One `turn/start`; at the stream's receiving end the model's user message is the guide and then the delivery's text unchanged, once | The guide given as `developerInstructions` at a resume |
| T9 | Real (M3's given); Lines for what the binary does not send | A turn with an item of each kind that streams, and a command. Lines: a line that is not JSON; a notification the adapter has no kind for; an `agentMessage` with `delivery: "async"` | The rows of 4.3; **no `pid` in any `tool` row**; every line in one `raw` or, a delta, in none; for the command's output the `delta` rows lack the first chunk and the completed row has the whole. The unknown line: an `other` row and no failure. The asynchronous question: a `message` row, and no request | A delta that keeps its frame; a `pid` taken from `processId`; a request opened for an asynchronous question |
| T10 | Lines, the Codex adapter and the real core, the clock moved by the test | **When the quota is read, from the real `more`** (8.2's table). After the usage error with no `until`: the frame `more`; a second within the minute; a third after it; then no `more` for two hours. The same with an `until`. And two hours with no `more` at all, no `until` known and no push | One `account/rateLimits/read` at the first `more`, none at the second, one at the third; from the first on, one every 30 minutes until a read gives `true`. With `until`: the read at `until`, and none by the 30 minutes. With no `more`, no `until` and no push: no read at all | The core's call of `waits` dropped (the agent never wakes); a read with nothing waiting |
| F1 | Real (F0's given: runs 1, 2 and 5); Lines for the pages | A start with the feature off; one with it on; a resume with it off. Lines: the entry after the first page | The first call is written once, after the reply that gave `Up`, with the thread's id. Off: one `notice` row, `warning`, `show` true, and its frame; the text has the feature's name and says nothing of where the value is set. On: one row, `info`, `show` false, no frame. Nothing else differs between the two. The pages: one more call per page without the entry, each with a new id, the cursor and the thread's id; none after the page that has it | The reminder said when the entry says on; none when it says off; the call written before the thread's, or without its id; the read ended at the first page |
| F2 | Lines | **Cannot tell**: an error reply to the first call; to a continuation; a list that ends, after two pages, with no entry of the name | One row, `info`, `show` false, with that reason, and no call after it. In none a reminder | A list without the entry read as "off"; "cannot tell" sent to the user |
| F3 | Lines | **The read is not on the way to "up"**: the read's reply never comes; and it comes after the first prompt's echo | With no reply: `Up` at the thread's reply, `state idle`, a prompt written and confirmed by its echo, and no `notice` row of this. With the late reply: the same, and the row where the reply is read | `Up`, or the first prompt, waiting for the read's reply; a start failed by it |
| F4 | Lines | **A close while the read has no reply**; and with the first page read and its continuation unanswered | The close goes as 6.1 has it, and no step of it waits for a reply. No `notice` row of this | A close that waits for the read's reply |
| A1 | Real (M13's given); Lines for the two the binary does not give | A command approval. Lines: `availableDecisions` absent; an option the adapter has no id for | The options are the three the request lists, with the ids of 5.5; the answer written is the option's payload as it came. Absent: the four of a file. No id of ours: `other:1` | A payload rebuilt from the id; a `decline` offered that the request did not list |
| A2 | Real (M13's, M14's and M15's given) | **Each option a request offered, answered once**: a command's three, a file's four, the three of `permissions` | The answer written is the option's payload as it came (for `permissions`, `{permissions, scope}` as 5.5 has it). **Settled when the write is done**: `done`, `Answered`, one `settled` row, `answered`, the delivery `effect`; from it the agent is not `blocked`. Codex's `resolved` after it is a log line. The item's end and the turn's end are rows of the output, for a `cancel` too, whose turn ends `interrupted` | A word said at an item's end or at a turn's end; an outcome that differs by option |
| A5 | Real (M18's given); Lines for the order the binary did not give | **An answer and a stop of ours in one turn.** Real: a command's `accept` and an interrupt, both orders of writing. Lines: the interrupt's `resolved` read before the answer (the answer is then "not written", `request_ended`) | Where the answer was written: `done`, `Answered`, `settled` `answered`, at its write, in every run, **though the item ended `declined` or `failed`**: the output's rows say that, and the record of the answer does not. Lines: `withdrawn` at the `resolved`, and the answer never marked. The stop: `Interrupted`, by its own rule, in all | An answer put "in doubt" because a stop was written too, or because its item was declined; a request settled by its turn's end |
| A8 | Real (M9's given) | Two approvals open at once, answered in reverse order | Each reply is addressed with its own request's id and built from its own option; each write settles its own request, and each later `resolved` names its own and is a log line | A word given to the request answered first |
| A10 | Lines | **One harness's id, two requests of one generation** (K5's histories on the Codex adapter): the first answered and resolved, a second with the same id answered, then a `resolved` of it; two of one id with neither resolved, then a `resolved` of that id; two calls of one id, neither answered, and an answer for the second | `Resolved` carries the second's number, and no word is said of the first. No word at a `resolved` that two are owed. No write for an answer whose reply could not name one call: "not written", `cannot_read`, no mark | A request found by the harness's id; a reply written when two calls of its id await one |
| A11 | Real (M14's given) | A file approval | The diff of the `fileChange` item is in the `request` row | — |
| **The two tables of 5.5** | Core and Lines | **The answer's table**, each of its nine rows through the real core and the keeper's table: the five guards, each made to be the first that holds (a close read, for an open request and for one answered before; the harness ending after the adapter's `Failed`, the request open; the request settled; a second answer; an unreadable one and one the adapter wrote nothing for); the write done, `Resolved` for a call's reply, `AnswerRefused`, a close and the harness's end. **Between the mark and the write done**, a death: the mark alone. **The request's table**, apart: each of its four states from what settles it. **From the file**, by a new generation: an unreadable or missing file; an outcome row of each kind with each `settled` row it can stand beside; the mark alone; neither | The `how`, the delivery's end and reason and the code the page takes its words from are the answer's row; the request's state is its own row, **whatever the answer's receipt was**: `answered` stays under a `closed` receipt, and an open request under `harness_gone` becomes `gone` only at `settle_all`. From the file: the recorded outcome and the recorded `settled` row, each as it is; a missing file is `unknown`, never `moot`; a refused answer's request is `withdrawn` and no card is pending | A request's state taken from the answer's receipt; `withdrawn` written over `gone`, or `gone` over `answered`; "nothing was written" said of a file that could not be read |
| **The last request, across the layers** (inputs.md 2.3) | Daemon (14.1.2's kind), the fake harness | (1) One agent, one pending request, the only one of its intent; the user's answer is delivered and written. (2) The same with a second request pending for the same intent | (1) At the answer's `outcome`, with no further line of the harness: the request's row `answered`, the card closed, "needs you" without it; a team's finish and `intent done`, refused until then for the pending request, are accepted; the agent's row is not `blocked`. (2) The first card closes the same way; the finish and `intent done` are still refused, and the agent still `blocked`, until the second is settled | A request that stays pending until a later frame of the harness; one request's settling releasing what another holds back |
| R1 | Lines | Each of the six refused kinds, and a method not in the schema | **What they have in common**: a reply is written before the next line is read; an `other` row; a notice with `show`; no request opened, the state not `blocked` | A refused request opened; no reply written |
| R2 | Real (M8's given) | An MCP form; a call of a tool the test registered | The form: the result `{action: "decline"}`, its server gets the decline, the turn completes. The tool: a JSON-RPC error, its item fails, the turn completes | An error written to an MCP form |
| R3 | Lines (shapes: Q1's, `isSecret` set) | A question with one question marked secret | Refused as R1, by an error; nothing of it in a `request` row | A secret question shown |
| Q5 | Real (Q1's given) | A question as a request | `form` as 5.5; **`holds` true, by the adapter's choice**: the agent is `blocked`; an answer `{<id>: [text]}` is written as `{answers: {<id>: {answers: […]}}}`; `other` true where `isOther` | `holds` read from `isBlocking` |
| Q6 | Real (Q3's given) | A question answered; the control, ended by a stop of ours with no answer | At the write: `done`, `Answered`, `settled` `answered`, the agent `working` while the turn goes on. The control: `withdrawn` at its `resolved` | A question's answer left `handed` after its write; a question settled at its turn's end |
| Q7 | Lines | **The history of rule E**: a question nobody answers while items of its turn start, the turn completes, and no `resolved` comes; then an answer | Step by step as the history: the request open and the agent `blocked` through the items and the turn's end; at the answer's write `done`, `Answered` and `settled` `answered` | A question settled or its agent freed by an item or a turn's end; an answer refused because the turn went on |
| D1 | Real (M20's given) | The denial | A request `denied`, `holds: false`, `expires` 1 minute, one option `approve_retry`, `summary` the command, `why` the rationale, `item` the target, or none | A second option; `holds` true |
| D2 | Real (M20's given) | The answer, `{}` | The answer is a call: nothing at its write; `Resolved`, by the reply to it: `done`, `Answered`, `settled` `answered` | — |
| D3 | Core; and Lines | **An answer delivered twice** (the request in `owed` again) | One call written | — (the core's rule; on the real binary it is X5) |
| D4 | Lines (shapes: M20's refusal) | An error reply | `AnswerRefused`: the answer `refused`, `settled` `withdrawn`, the error a notice | "In doubt" for an error |
| D5 | Real (M21's given) | A review that timed out | A notice; no request | A card for `timedOut` |
| S1 | Lines | `adapter::second_marker` for `codex` and a session, with no harness running | `CODEX_THREAD_ID` and the session | — |
| S2 | Daemon (14.1.2's kind), the runtime made with a function of the tests that names a marker | **The second marker, from the real read of a dead generation.** The sweep's own entries (the close of a dead generation, and the sweep before a spawn), over a real file. **Each history states its fence**, the generation `launch.json` names: the sweep looks by a second marker only for the generation that is the fence, with the lock (6.4; an earlier generation is looked for by its exact marker alone). *The fence is the swept generation* (one generation, dead, the fence 1); **and the same after the agent was claimed for generation 2**, before that spawn's sweep, the agent row's session empty. *The fence has moved on* (two generations, both dead, the fence 2): at the sweep before generation 3's spawn and at a close of generation 1. Each is a history of its own, with one process standing by that carries only the second marker | *The fence is the swept generation*: the sweep's set takes that process, by the harness and the session of the `launch` row; after the claim it takes it still, **though the agent row's session is empty**: the row is not read for it. *The fence has moved on*: the sweep before generation 3's spawn takes it, for generation 2 (it goes through every generation below 3, and generation 2 is the fence); the close of generation 1 does not take it (it looks for generation 1 alone, which is not the fence) | The sweep asking with the agent row's session, or with none; a second marker looked for of a generation that is not the fence |
| S3 | Daemon, the same runtime | **The second marker, from the real read of the list.** `Agents::processes()`: an agent whose row has a session; one with none. And a row whose session changes between the list's two reads of the rows | The process that carries only the second marker is listed for the first and not for the second. The changed row makes the list read again. An entry says that the process is of that agent's session and nothing more (the value does not tell generations apart, 6.3) | The list asking with no session; an entry that pairs one read's processes with another read's row |
| X1 | Real, the whole sidecar | A message to an agent on the real binary under `ask`, **the sidecar started with a made-up agent token in its own environment**: a prompt; a command the scripted model asks for that prints the five variables; its approval, `accept` through the test's endpoint | `taken`'s evidence, `used`, `pending_added`, the answer `done`, the turn's end, `state idle`, in the order the notices give; **the command's output has that token, and a `PATH` in which the sidecar's own directory stands before the launch's entries (after whatever Codex itself puts first: M19)** | The adapter's environment not the host's |
| X2 | Real, the whole sidecar | A stop mid-turn; a close mid-turn with a tool running | The turn ends interrupted, `stopped_by`; the close's outcome lists the tool's shell `ended` | — |
| X3 | Real, the whole sidecar | The sidecar killed mid-turn with a request open; generation 2 on the same file and session, **its `Launch.guide` another than generation 1's**; then a prompt to it, whose turn runs a command that prints the five and completes | It resumes the thread, `resumed: true`. **Bounded by that interaction and not by a silence**: in everything read up to the end of that turn, the old request was not asked again. The model's input for that turn, at the stream's receiving end, has one user message: the new guide and then the delivery's text unchanged; the prompt after its echo carries none. The command's output has the five | The environment not set at a resume; the guide not given, or given as `developerInstructions` |
| X4 | Real, the whole sidecar | `auto`: a denied command; nobody answers | The card is open while the turn goes on and the agent is not `blocked`; `withdrawn` at the limit (set short by the test through the adapter's one constant, as a parameter of its constructor) | — |
| X5 | Real, the whole sidecar | `auto`: a denied command, answered; the test's endpoint drops the connection before it has taken the outcome and gives the same answer again in `owed`; then a prompt | The model's input for that prompt, at the stream's receiving end, carries one consent; one call is in what the sidecar wrote | A second call for a request given twice |
| V1 | Live | The handshake, `model/list`, `account/rateLimits/read` | As 5.1, 5.8, 8.2, for the account | — |
| V2 | Live | One prompt and its echo, with usage | T2 and T6 on a real model | — |
| V3 | Live | One stop mid-turn; one resume after a kill | As X2, X3 | — |
| V4 | Live | One approval a real model asks for, declined | As 14.2 | — |

**The clauses of 14.1's row, against the cases.** A request that holds nothing: H1 ("a
held prompt" in that row is void, section 15). Its limit: H2 to H6. The completed item's
frame: M3. The replies and the environment: M4; the environment in a real tool: M19, T1,
X1, X3. A question by the adapter's word: Q5, Q6, with K1. The retry action against the
real binary: M20 and D1, D2 (the call's shape, `{}`), X5 with D3 (one write for an
answer delivered twice), D4 (the row's "an error reply cannot be confirmed" is older
than 5.5, which holds: `refused`), M21 with D5 (a timed-out review). `CODEX_THREAD_ID`:
M5, S1 to S3. `processId`: M6, which found it is no process id; T9 holds that none is
mapped. The row's "the mapping as a contract test for each kind of request and each
option, each row of 5.5's matrix" and its "cannot be confirmed unless an effect proves
it" are void (decision 169): what each kind offers and how its answer is written is
M13 to M15 with A1 and A2, and an answer's record is the two tables of 5.5. An answer
and a stop of ours in one turn: M18, A5. The frames after an
answered question: Q3, Q6. The effect of a refusal: M8, R2. The marker on an MCP
server: M7. A prompt confirmed: T2 (the reply confirms nothing since section 15). No
second write: T3, D3, X5. The join: M2, T4. An answer racing an interrupt (one race, a command's `accept`), and a late
`resolved`: M18, A5, with K2 in the core; which request a `resolved` names:
K5, A10. An unknown request refused: R1, R2.
The 429: M12, T7; the reads that follow it: C2, T10. What the model is actually sent as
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
| 8.2, "When that read is made" | The reads as the sidecar's, with no way from the core's `more` to the adapter | The core tells the adapter of each `more` read while the quota is used up (`waits`); the reads and their timers are the adapter's | Commit 3, commit 5 |
| Section 10's sketch | `Fact::Withdrawn`; `ItemStarted` absent there, present in the code; the words about a request with the harness's id, `Asked` with no number and `HarnessRequest` with none; `second_marker` without `self`; `prompt` without the guide; no `waits`; an adapter made from the launch alone | The trait as commits 1 to 3 and the removal leave it | Commits 1 to 3 |
| 14.1's row | "the core settles an answer by `Proved`, `Resolved`, `Withdrawn` and the harness's death alone"; "a prompt confirmed by the reply and by the echo"; "an error reply cannot be confirmed" | The two words of rule E; as 15.2 and 5.5 have the other two | Commit 1, commit 5, commit 7 |
| 5.1 | `adapter/codex/VERSION` "shown on the machine page"; `availableDecisions` "exist only" with `experimentalApi` | There is no such file: nothing reads the version ("The version"). The list of decisions comes with the capability and without it (M1) | The removal; commit 5 |
| 5.5, a model's question; 14.1.3, rule C | "`holds` as `isBlocking`" | `holds` is true for every question, as the adapter's cautious choice; the field is not read (it was `false` in every frame). The history of a harness that goes on with a request open is kept, with `holds: true` | This revision; commit 6 |
| 5.5, a command's options | "Absent: `accept`, `acceptForSession`, `decline`, `cancel`" as the usual case | The request lists them, and on 0.174.0 lists no `decline` and no `acceptForSession` (M13): the card has none | This revision; commit 6 |
| 14.1.3, rule M and every "recording", "Replay", `recorded/`, `made/` | Kept frames as the evidence, replayed by the tests that need no binary | The use case is the evidence; nothing is kept; the kinds Core, Lines, Real, Live (decision 167) | This revision |
| 14.1.3, OPEN 15 | A question that does not stop its agent and that nobody answers | Not asked of the user: every question is given as one the harness waits on, by choice, and the history of rule E says what follows if the harness goes on; the asynchronous one is no request (OPEN 21) | This revision |
| 4.1, a streamed delta | "The completed item's frame has all that its deltas streamed" as the whole of it | So it is; and for a command's output the completed item has more: a first chunk that came in no delta (M3) | This revision |
| [delivery.md](delivery.md) section 5 and section 8; [runtime.md](runtime.md) 8 | "N2.4's contract test fixes the list", "measures whether Codex shows where the model first reads a joined input"; "a contract test of N2" | The list is the adapter's (5.2); no case measured where a joined input is first read, and `used` is the first item of the model's output after the echo; the mapping is 5.5, of which the use cases answered nine options once each | This revision |
| 5.5 (the observations, an option's line, "in doubt" at `Unproved`, a late proof); 14.1.3, rule P and "The version"; 6.2, 6.3, 6.4 and 14.1.2, where a second marker was asked with a version | An answer's record claims what was observed of the thing its request names; nothing is concluded on a version the cases were not run on | **workriver does not verify what the harness did with an answer.** Its record is: not written, and why; written, and the request then over; refused. A request ends at the harness's word. Nothing reads the version | Decision 169; the removal |

#### Not in N2.4, and whose it is

| | Whose |
|---|---|
| The daemon's record of a request, an answer made from the user's act, `hello.pending` read | `inputs`: N4's slice A2 |
| The cards, their texts by `kind`, "when it ends" | The page: N4's slice P6 |
| A request through the card to a real Codex and back | N2.5 |
| The row `waiting_quota`, its message, the reminders, harness detection and the caller of `models` | N2.6 |
| The case table's cells end to end with the daemon; the file's size with `raw`; a sidecar's memory | N2.7 |
| The product's `workriver host`, which calls `host::run` with the table | The cutover |
| The guide's text, and the daemon's writing of `Launch.guide` | The slice of the command line and the guides; until then no guide is given |
| Linux | 14.2, on EC2, with N2.3's and N2.7's |
| An MCP form answered; history read to settle anything (5.6); `harness check` | Not planned |
| Claude | N3 |
| Where the reminder that Codex's question feature is off is shown besides the line in the agent's output, whether it comes under "needs you", and its sentence in the page's three languages (decision 165) | The page: N4. N2.4 gives the `notice` row and its frame, in English |
| A card, or anything under "needs you", for a question Codex sends as a message (`request_user_input_async`) | Not planned: OPEN 21. N2.4 gives its `message` row |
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
  (decision 169). A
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
- **No `tool` row of a Codex agent has a `pid`**, and decision 97's tie ties nothing
  for it ("The command's process"; OPEN 25).
- **A question the model marked secret arrives unmarked** on 0.174.0 and is shown and
  stored like any other (OPEN 23).
- **A start that Codex refuses fails with Codex's own sentence as its reason**,
  whatever it is (5.1). The two refusals seen were of temporary configurations that
  selected a profile; whether every such configuration is refused is not a checked
  point. workriver changes no file of the user's.
- The scripted stream is not a model: what a real model does with a decline, a consent
  or an answer is seen only in the four Live cases, once each. Nothing shows a real
  subscription running out (14.2).
- Whether the question feature is on is read once at each generation's start. A
  configuration changed while the agent runs is not seen until its next start. The
  adapter does not see which layer of Codex's configuration gave the value, and the
  reminder claims nothing of it. **A managed requirement was not run** and a profile
  could not be: no case has shown that the list agrees with what Codex does under
  either. Each reply to the list, every feature's name and state, is kept in the
  agent's file. The reminder is a line in the agent's output, in English: it is not
  under "needs you" until the page puts it there.
- The cases are run by hand until there is a CI (decision 168): between a change of
  the installed Codex and the next run, nothing has compared that version with a list.

#### OPEN, for the user

Each is a choice the user sees or must make. The numbers go on from 14.4's. Each option
says what it costs against what he has already decided.

**Asked by the revision made after the measuring** (21, 22, 23 and 25; 20 and 24 were
withdrawn with decision 169 and are listed under "No longer to be asked"). Each is
written so that it can be read without the rest of this file.

| # | The choice | Options, and what each costs | Recommended | Can the build go on without it |
|---|---|---|---|---|
| 21 | **Codex has a second way to ask you a question, one that does not stop the agent** (this is most likely what you saw on 2026-12-04). The agent writes the question, with its choices, as an ordinary message in its output and carries on; Codex expects the reply, if any, as a later message to the agent. Codex sends workriver no request for it, so there is nothing to click and nothing to "answer" in the technical sense | (a) **Show it as what it is**: a message in the agent's output. You answer by sending the agent a message. Nothing appears under "needs you", so you see it only when you look at that agent. Nothing to build. (b) **A card under "needs you"** with the choices; clicking one sends the agent a message that quotes the question. Cost: a new kind of card that Codex knows nothing about; a rule is needed for when an unanswered one goes away (it would otherwise block "team finish" and "intent done" for as long as it sits there, or need a time limit); the wording of the reply is ours to invent, since no test has seen Codex's own. (c) **Tell the agents, in their guide, to ask you through workriver** (a message to you in the channel, or a gate) instead of this tool. Cost: a sentence in the guide; an agent may still use the tool, and then (a) applies | (a) now, with (c) when the guides are written. (b) only if you find you miss such questions in practice: it is a design of its own | Yes: N2.4 builds (a), which is nothing |
| 22 | **When Codex asks you to approve a command, it no longer offers "decline".** On 0.174.0 the choices are: run it; run it and always allow this kind of command; cancel. Cancel **stops the agent's whole turn**. (For a file change Codex still offers a decline that lets the agent go on.) You decided on 2026-11-29 that the card shows what Codex offers | (a) **Show the three, and say plainly what cancel does**: "Stop the turn". Afterwards the card says "answered: stop the turn"; what the turn then did is in the agent's output. To refuse and let the agent try something else, you cancel and then send it a message. Nothing to build but the wording. (b) **Add a "decline" of workriver's own**: workriver cancels and then sends the agent a message "the user declined this command; go on another way". Cost: two actions that can each fail on their own, a message you did not write sent in your name, and a button that does not do what the same button does on a file card | (a) | Yes |
| 23 | **A question the model marks "secret" reaches workriver unmarked.** You decided (decision 91) that a secret question is refused, because an answer is stored and synced. On 0.174.0 Codex drops the mark before it sends the question, so workriver cannot tell a secret question from another: it would show it, and store what you type | (a) **Accept it as a stated limit**: the card says, on every question, that the answer is stored; you do not type secrets into it. Cost: decision 91's protection does nothing on this version. (b) **Refuse every question** until Codex carries the mark. Cost: the question card you asked for does not exist for Codex agents. (The question feature is off by default in Codex and workriver does not turn it on, so today this concerns only a user who turned it on himself) | (a), with the sentence on the card | Yes |
| 25 | **After a crash, workriver can find fewer leftover processes of a Codex agent than planned.** You decided (decision 97) that workriver notes the process id of each command Codex runs, so that after a crash it can end what those commands left running. Codex's number turned out not to be a process id, so that cannot be done. What still works: workriver's own tag in each command's environment, and Codex's session variable (your decision 96); together they find a command and what it started, unless a program wiped its own environment. An ordinary close is not affected | (a) **Nothing replaces it for now.** After a crash, a leftover that carries neither tag is not listed; you end it by hand or it goes at the next restart of the machine. (b) **A looser replacement**: each time a command starts, workriver reads which processes are under Codex at that moment and remembers their sessions. Cost: a read of the process table at every command, and it remembers "whatever was there about then", not "this command's process" | (a). Decision 96's variable already covers nearly all of what 97 was for; (b) can be added later if leftovers are seen in practice | Yes |

**Settled** (14, 17, 18 and 19, each by a decision of the user's; each row stays here as
the record of what was chosen between):

| # | The choice | Options, and what each costs | Recommended | Can the build start without it |
|---|---|---|---|---|
| 14 | **Settled by the user's decision 163**: the tests that need the real Codex, the Live cases included, are run directly when they are needed, without asking the user each time. The row as it was asked: **The four Live cases use the user's Codex login and a few model turns** (about six turns in all, small). The login would be read from the user's own Codex directory into a temporary one for the run and removed after it; nothing else of that directory is read | (a) Run them once, at the slice's end, when the user says so. Cost: those turns of his subscription, and his login copied for the run. (b) Not in N2.4. **This puts off the verification against a real account itself**, not only its place: N2.7 runs a scripted Codex (14.1) and shows nothing of an account. N2.4 is then delivered with "the account: not verified" (the handshake, `model/list` and the rate-limit read for a real login, a real model's approval), until some later run is asked for. (c) The user runs the one command himself and gives the output. Cost: his time; nothing of his is read by an agent | (a). N2.0 did the same for one turn | Yes: commits 1 to 7 need no account; only V1 to V4 wait |
| 17 | **Settled by the user's decision 162: (a).** The user updated Codex himself before commit 4; the installed version is codex-cli 0.174.0, and commit 4 measures it. The measurements taken on 0.172.0 (N2.0 to N2.3) are not carried over. The row as it was asked: **Which Codex version N2.4 is measured on.** It is one version: the one installed when commit 4 runs. What decides it is which version his agents are to run on: what is concluded from a measured behaviour (the rows of proof, the two findings that name a process) is concluded on that version alone, and what a question does is shown for that version's app-server alone. 0.172.0 is installed; the question that does not stop its agent was seen in the terminal of 0.173.0. The user updates Codex himself; no agent does | (a) The user installs the version he means to run, 0.173.0 or later, before commit 4. The Q cases then show what that version's app-server gives a client. **They do not show by which way the terminal showed him that question**: no case goes through the terminal, and that stays "not verified" either way. Cost: the measurements N2.0 to N2.3 took on 0.172.0 are not carried over; commit 4 takes its own on the new version in any case (rule M). (b) Commit 4 runs on 0.172.0. Cost: the four questions are answered for 0.172.0's app-server only, and once he updates, his agents run on a version nothing was measured on, with every approval answer "cannot be confirmed" (decision 161), no `pid` and no second marker, until the Real cases are run again. **Not an option of the same size** (the words of the question as it was asked then, before decision 167; kept as history, and no recording is made now): both versions, each with its own recordings and its own Real run. That is supporting a second version, which nothing asks for today; it would be added scope | (a) | Yes for commits 1 to 3; commit 4 waits for the version to be the one he wants |
| 18 | **Settled by the user's decision 164: (a).** workriver sets nothing of Codex's question feature in N2.4; it may be asked again after Q0. The row as it was asked: **Whether workriver's Codex agents may ask questions at all.** N2.0 was sent one with Codex's question feature set at the thread's start; workriver does not set it (5.5). **What Codex does with the feature not set is not known**: Q0 records it, and this row then says what a user gets by default | (a) As now: the user's configuration decides. Cost against decision 91: the card he asked for appears only where his configuration makes Codex send a question; whether that is every user or only one who set the feature is Q0's finding. (b) workriver turns it on for every Codex agent, once the card can be answered (N2.5). Cost: workriver sets an experimental feature of Codex that the user did not set; and every agent can then open a question that stays pending, with what OPEN 15 says of that | (a) for N2.4: it sets nothing, whatever Q0 finds. (b) is to be decided after Q0, and with OPEN 15 if that comes to be asked | Yes |
| 19 | **Settled on 2026-12-05 by the user's decision 161: (a), the cautious mode. Lifted by the user on 2026-12-06** («去掉»), with the proof of an answer that it guarded (decision 169; "The version"). The row as it was asked: what an answer to an approval shows on a Codex version nobody measured: (a) cautious, "cannot be confirmed" until the cases are rerun and workriver rebuilt; (b) compatible, the rows of proof used on every version | — | — | Settled then, lifted since |

**No longer to be asked:**

| # | The matter | Why not |
|---|---|---|
| 16 | If the reply to a thread's start or resume gave back the tool shell's environment, the agent's token would be in a kept frame | M4: not found. The token is in neither reply and in no frame of the resumed app-server |
| 15 | A question that does not stop its agent, and that nobody answers | Not a choice of the user's any more: the adapter gives every question as one the harness waits on, by a stated cautious choice, and the history of rule E says what follows if Codex goes on. The asynchronous question is not a request at all: OPEN 21 |
| 20 | Whether to keep decision 161's gate: no confirmation of an answer on a Codex version the cases were not run on | **Withdrawn.** The user removed the gate on 2026-12-06 («去掉»), with what it guarded (decision 169): workriver confirms nothing of an answer on any version, so there is nothing to hold back ("The version") |
| 24 | What the user is told where an answer's record is narrower than the option he clicked ("the command ran" for "run and always allow") | **Withdrawn.** By decision 169 no record says what came of an answer: the card says "answered: <option>", and what the harness did is in the agent's output. Nothing is narrower than anything |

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
were collected on it and the list reviewed (14.1.3, rule M). There is no CI before the
cutover to main (decision 168), so until then that run is made by hand.

**On EC2, later** (the user's budget and rules of 2026-11-30; Codex against a cheap
Bedrock model, no Claude): section 6.2's Linux column and `getsid` on Linux; the lock and
`setsid` there; N2.3's and N2.7's cells on Linux. Nothing is compiled on a 2 GB machine.

### 14.3 Dependencies N2 adds

| Crate | For | Licence, upkeep | Size |
|---|---|---|---|
| `tokio-tungstenite`, without TLS | The sidecar's WebSocket client | MIT; maintained, the usual one for tokio | It is what axum's `ws` feature builds on, so one copy serves both sides |
| axum's `ws` feature | The daemon's `/api/sidecar` | axum is a dependency already | — |
| `rusqlite` in `workriver-sidecar` | `output.sqlite` | Already in the workspace (bundled) | None added |

Turned down: nothing. Process and signal calls stay on `libc`, `libproc` and `procfs`,
which the carried code already uses.

### 14.4 OPEN, for the user

One is left, and it is not to be decided now.

| # | The choice | Options | Recommended | N2.1 without it |
|---|---|---|---|---|
| 4 | Running agents at an upgrade that changes the sidecar protocol | (a) each is closed at its first reconnect and recovered on the new version (a worker by its teamlead). (b) each finishes its turn first. (c) each stays `lost` until the user ends it | (a). **And not to decide it now**: the refusal carries what to do (`then`, 3.2) and a version-1 sidecar can do all three, so the choice is made when a protocol change is first shipped. If it were built into the sidecar it would be a one-way door of the first binary | Yes: the three are built whatever is chosen |

**No longer open**, each written where it belongs:

| Was | The user's decision | Written in |
|---|---|---|
| OPEN 1, the time limits | 87: events first, two deadlines | 2.7, 4.4, 6.1, 14.5 |
| OPEN 3, a process that stands in the way | 88: (i) a sidecar that holds its lock and does not answer, `lost` or `starting` after a daemon restart, is ended by the user's sweep alone, never by the daemon; (ii) a harness that lives on after its sidecar is certainly gone is ended by the daemon itself, that one process, after its pid and start time are checked again | 2.6, 2.7, 6.5 |
| OPEN 6, leaving `waiting_quota` | 89: by itself, when the harness says the account may be used again; it is `idle` again and waiting messages are delivered by the ordinary rule; workriver sends no prompt of its own. Stated limit: the message whose turn hit the limit is not sent again | 8.2 |
| OPEN 7, the message to a restarted agent | 90: one system message in its place, in two texts | Section 9 |
| OPEN 11, a request that is not an approval | 91: a model's question is a card answered on the page; one marked secret is refused; an MCP server's form is refused for now | 5.5 |
| OPEN 5, `ask` and `auto` for Codex | 92: both as measured; under `auto` a denial is a card with one action, "approve one retry"; a timed-out review is a notice | 5.1, 5.5, 4.5 |
| OPEN 8, processes without a readable marker at a close | 93: the normal exit first; then what is tied by the tree read while the harness lived, or by its session, is ended after pid and start time are checked again; a crash goes by the marker | 6.1, 6.4; runtime.md 5 |
| OPEN 9, what the previous generation left, at a recovery | 94: ended before the new start; the restart message says so | Section 9, 6.4 |
| OPEN 10, after the user's force-end | 95: it stays ended, with a start button; a real crash of a manager or a teamlead is still recovered | 6.4 |
| (not an OPEN: the user's own idea) | 96: for Codex, `CODEX_THREAD_ID` equal to the session is a second marker, an extra clue, within its limits | 6.1 to 6.3, section 10 |
| (not an OPEN: the user's requirement) | 98: the file keeps every frame the harness returns whole, in `event.raw`, beside the mapped fields; a read returns it only when asked | 4.1, 4.3, section 7 |
| (not an OPEN: the user's own idea) | 97: a `tool` row keeps the command's process (`pid`, `start`, `sid`); a crash sweep also takes the session of each recorded command process. No listing by working directory; the page says what is left can be ended by hand or by restarting the machine | 4.3, 6.3, 6.4, section 9 |
| What a start after a recorded close does with what that close left | 144: before every spawn of an agent, what its earlier generations left is swept; what cannot be ended does not stop the spawn and is told | Section 9, 6.4 |
| OPEN 13, decision 97 when the recorded command's shell is gone at a crash sweep | 145: what has that session is shown as "could not be confirmed as this agent's" and ended by the user by hand; with the shell alive everything in its session is ended | 6.4, 6.3 |
| OPEN 12, is anything exempt from decision 98 | 99: what is wanted is the complete output. A streamed delta keeps its mapped text and no `raw`; the completed item's frame, which holds the whole text, is kept whole, like every other frame. An adapter may join deltas into one row | 4.1, 4.3, section 7 |
| (settles the review's first finding on the write-back of decision 92) | 100: the `denied` card goes the one path of every approval, with a time limit; unanswered at the limit it is settled as declined by the sidecar, and nothing is written to the harness. 1 minute in the first version, adjustable in one place. It never holds its agent | 4.5, 5.5, 14.5; inputs.md 2.3 |

Decided here and not asked (the former OPEN 2): a sidecar whose daemon never comes back
waits without limit (2.5). And: a server request of a kind the adapter does not know is
refused at once, as are registered tool calls, token refresh, attestation and legacy
approvals (5.5). And, after the check of slice N2.1: a refused sidecar writes no held
prompt, under `stay` too (void since section 15: no prompt is held).

### 14.5 Every time in this file, against "events first" (decision 87)

The values are the first version's and **[two-way]**. None is a question for the user. (The 1 minute of
a `denied` card is the user's own value, decision 100; it is two-way like the others.)

| The time | What the user sees of it | Can an event replace it? | Now |
|---|---|---|---|
| The harness's start, at the sidecar (was `T_up`, 60 s) | A launch that fails | Yes: the harness's exit, or its refusal | **Removed** (2.4) |
| The launch deadline, `T_launch`, 120 s | "Starting" that ends in a failed launch | No: nothing says "it will never come up" | **Kept**, one for the whole launch; recorded at the launch's ask (the sweep before its spawn first asked, B8) and read from that record by every reader (2.7) |
| A prompt or a stop written and not confirmed (was `T_confirm`, 60 s) | "Cannot be confirmed" | Yes: the confirmation, an error, the turn's end, a death, the user's close (a stop settles no prompt: decision 137) | **Removed**; the page shows how long it has been in progress and that the agent is held at it (4.4) |
| A close's forced end, `T_close` (was 10 s) | A close that reports what it could not end | Partly: a process's exit is an event and ends each wait early; a process that ignores a signal gives none | **Kept and shortened** to 5 s in all (6.1); a sweep's waits and 2.8 are the same |
| A request called ended 5 s after its turn's end with no `resolved` | An approval card that closes as withdrawn | Yes: `resolved` itself (measured to come after the turn's end) | **Removed** (5.5) |
| **A `denied` card nobody answers, 1 minute** (decision 100) | The card closes as "not approved in time: recorded as declined"; until then it is a pending approval with all that follows (5.5) | No: nothing of Codex ends the offer (measured), and the agent does not wait on it | **Added, as a deadline where no event can come.** The sidecar's timer, counted from the `request` row's time; one constant of the Codex adapter |
| The sidecar's exit after its harness died (was 5 s) | An agent that becomes `stopped` | Yes: its report being written | **Replaced**; the forced end bounds it (2.8) |
| Observing an unbound agent again (was 1 s doubling to 60 s) | How soon a `lost` agent whose sidecar died becomes `stopped` | Yes: the child's exit, or the instance lock coming free | **Replaced** by the event (2.6). A short repeat (250 ms to 5 s) is kept only while a harness that is not ours outlives its sidecar: an event exists for that on each system and can replace it later. The first observation at least 1 s after first sighting may send TERM. The first at least 5 s after TERM may send KILL (6.5) |
| A free lock and a `harness.json` with only this generation, younger than 5 s | A lost or starting agent can be declared dead | No process was recorded to watch | Observe again when the file reaches 5 s, the forced end of a close (2.6) |
| Nothing received for 45 s | `lost` on an agent whose sidecar hangs; "its sidecar does not answer" | Not in the one case it is for: a process that hangs with its socket open. A connection that closes is an event already | **Kept** (3.1) |
| The quota read every 30 minutes when no reset time is known | When an agent that waits for quota goes on | Partly: the reset time, a push, a message that arrives | **Narrowed** to "something waits and no time is known" (8.2) |
| Idle reminders, 10 and 30 minutes | The reminder messages | They are periods of nothing happening: a time is what they are | runtime.md section 6, the user's; not changed here |
| The first frame within 10 s; ping every 15 s; reconnect 250 ms to 5 s; a refused sidecar trying again every 60 s; the lock's retry for 2 s; the consumer's pause after a panic | Nothing, but a delay | — | Internal, **[two-way]** |
| The login shell's PATH within 5 s; the model list within 10 s | A daemon that starts with its own PATH; an empty model list | No: a program that hangs gives no event | **Kept** (2.1, 5.8) |
| `head` at most every 200 ms; output rows committed every 100 ms | How live the output is | They are rates, not limits | Kept (perf.md item 14) |

## 15. The version-1 door, after decisions 102 to 115

Slice N2.1 (`crates/workriver-sidecar`) is merged with version 1's frames, its file and
its fixtures. This section is the whole difference between that and what
[delivery.md](delivery.md) needs. **Verdict: the version stays 1, and the file's `format`
goes to 2** (the action row's key, 4.1: what a key means is part of a file's format, and a
reader of the other format must meet the file as unreadable, not misread it). No sidecar
and no file exists outside tests, so the rule "the version changes only when the meaning
of something existing changes" (3.2) is met by changing version 1 itself, once, before
anything ships; format 1 is not migrated, as no installation has a file of it. After the first release every line below would be a
new version.

### 15.1 Stays as it is

| What | Why nothing changes |
|---|---|
| `hello` and all its fields; `state`, `stopped`, `quota`, `pending_added`, `pending_settled`, `notice`, `compacted`, `head`, `closed` | They report what is so of the agent and its requests. None is about a delivery |
| `outcome {seq, action, how, again?}` and the spelling of `done`, `not_written` (`closed`, `harness_gone`, `request_ended`, `cannot_read`, and the added `in_progress` and `nothing_to_stop`; `not_supported` is removed) and `in_doubt` (`no_echo`, `gone`) | The reports of 5.1 of delivery.md are these, read anew by the daemon. (As this section was written, prompted was "taken"; it is `effect` now, by either evidence: delivery.md row 21) |
| `turn_ended {seq, turn, how, stopped_by?, posts}` (`by_action` is removed: an end names no delivery) | It is the evidence of rows 21 to 23 for a stop. It moves no message |
| `events {after}`, the position, the replay (3.5) | Unchanged |
| `refused {reason, speaks?, then?}` and the three `then` | Unchanged. What a refused sidecar does with a held prompt has no object any more |
| `Request {action, generation, what}` and `what`: `prompt`, `stop`, `answer`, `close`, and an unknown one | A delivery handed is this request. An unknown one is a fault, reported "not written: cannot read" (3.2) |
| The action id's text (3.4): `prompt:<message id>/<recipient code>`, `order:<id>` for a stop and an answer, `close:<thing>` | The id of a delivery's thing fits where the input's id stood. Each close is its own thing and its own action; the generation's `closed` ends every close of it |
| The file: `event` and its columns, `raw`, every event kind and body of 4.3; `action` and its columns (its key changes: 15.3) | The file was always the record of what the sidecar did and saw. It is now named as that: evidence |
| `action.state` `accepted` / `possibly_issued` / `done`, and the five steps of 4.2 | It is how far the sidecar's own write went. It was never the daemon's state, and it is not the delivery's |
| A turn is the sidecar's span; a stop names a turn's number (4.5, D6) | delivery.md §2 |
| The reader (`evidence`, `notices`, `page`, `read`, `part`, `head`); `RecordRead` and `recorded`, `recorded_at`, `recorded_for` are removed: `evidence` is the one reader of an action row | Row 17 uses them |

### 15.2 Added

The frames and values are additions an older reader would ignore or pass over by 3.2's
table. The last row is new code and no change of the file.

| What | Shape | Why |
|---|---|---|
| **`take`**, sidecar → daemon | `{"method":"take","params":{"free":bool,"turn":n?,"open":[seq,…]}}`. Not an event, no `seq` | "The supervisor asks, with its situation" (decision 104). `free`, `turn` and `open` are the three facts the four fit conditions read |
| **`more`**, daemon → sidecar | `{"method":"more"}`, no params | "There is something" (decision 104). It carries nothing, so nothing is given before `handed` is committed |
| **`used`**, sidecar → daemon, and the event kind `used` | `{seq, action, turn}`; the row's body `{action, turn}` | One of the two evidences of "took effect" (delivery.md 5), and the only one of a harness that has no echo. Without it the daemon would have to read the output rows of every turn to find the first |
| **`refused`** as a value of `how` | The bare string `"refused"` | Row 14: "the harness refused it outright" ends "did not take effect". Version 1 had no word for it and said "in doubt" |
| **A reader of a dead generation's event rows**, in the crate's reader (`file.rs`) | The rows of one generation above a sequence, as the notices they are, through the bounded page | 4.2 step 1. The mapping from a row to its notice (`notice_of`) moves out of the core to the crate's `notice.rs`, which both the core and the reader use; the file does not import the core |
| **`not_written: in_progress`** | The string `"in_progress"` under `not_written` | A second stop of a turn, or a second answer to a request, given by a keeper that broke B5: no attempt was made and the object is not gone (4.4) |
| **`not_written: nothing_to_stop`** (decision 137) | The string `"nothing_to_stop"` under `not_written` | A stop read for the running span when no named harness turn runs in it: no attempt was made and the object is not gone (4.4). The daemon reads it as row 14a. No sidecar that lacks the word has shipped (the adapters' table is empty until N2.4), so no `carries` name is added for it |

And in the adapter's contract (section 10), which is inside one binary and no door:

| What | |
|---|---|
| `Fact::Echo` is the harness's own item that carries the action id, and nothing else | For Codex the success reply to `turn/start` is no longer a confirmation (5.2). The trait is unchanged; the Codex adapter (N2.4) is written to this and nothing built changes |
| A fact for "the model's first output of this harness turn" | New: the core writes `used` from it, once per prompt. The fake harness of the tests gets a line for it |

### 15.3 Changed in meaning

| What | Version 1 as merged | Now |
|---|---|---|
| **`owed`** | Every request owed of the agent and generation, the unwritten ones too; sent again "whenever the set is refreshed"; a held request that a fresh `owed` no longer names is dropped and recorded "withdrawn" | **Once per binding: what was handed to this generation and has not ended.** It is never sent to withdraw anything: nothing that was handed is taken back. A request in `owed` that the sidecar has no row for is acted on as an `ask` |
| **`ask`** | "One more", pushed whenever a request's row was committed | **One delivery, only in answer to a `take`.** The sidecar may rely on having asked: a prompt it reads is written at once |
| **A prompt that is read while the sidecar is not free** | `busy`, and the prompt is held and written later | **Never held.** Written if the harness takes input (Codex joins it to the running turn, where it is echoed); "not written" after a close or with the harness gone (4.4). Decided by the user (decision 116) |
| **An error reply to a prompt's write** | "In doubt" (`no_echo`), settled when the span ends | `refused`, at once |
| **`done`, prompted** | The daemon read it as "delivered" (`confirmed`, `handed`) | "Taken". "Took effect" is `used` |
| **An event row above the position, of a generation known dead** | Not applied; only `recorded` was read | Applied from the file before `evidence` (4.2), by the new reader of 15.2, through the bounded page |
| **A file of a dead generation that cannot be read** | The delivery stayed in progress and the agent was not started | No evidence: `unknown`, a stop too; the agent may be started (4.2) |
| **The action table's key** | `id`, format 1 | `(id, generation)`, **format 2**: an attempt and its record are of one generation (4.1). A file of format 1 is not migrated: every reader meets it as unreadable, and no writer opens it. The in-place additions to a format-1 file (the `raw` column) go with it |
| **A stop read after a close; with the harness not up; a second stop** | `done`, `already_ended` | "Not written": `closed`, `harness_gone`, `in_progress` (4.4) |
| **`take.turn`** (decision 137) | The running span | The turn a stop can be carried out on now: the running span while a named harness turn runs in it. The frame's bytes do not change; a span that cannot be stopped yet is `free: false` with no `turn` |
| **A stop read for the running span with nothing to interrupt** | Nothing written, `done`, `already_ended`, the span ended, its unconfirmed prompts "in doubt" (`no_echo`) | "Not written: nothing to stop"; the span and its prompts are not touched (4.4) |
| **The reply "no active turn to interrupt", for a prompt of that span** | The span's unconfirmed prompts "in doubt" (`no_echo`) | Nothing: the reply is evidence about the interrupt alone (4.4) |
| **The reply "no active turn to interrupt"** | `already_ended` | `done`, interrupted: the write is proved, the turn's end decides (5.2) |
| **An echo that comes after "in doubt"** | Promoted the receipt | Sent as before; the daemon takes it as the message's evidence: `unknown` to `effect` (4.4) |
| **The quota read every 30 minutes** | "While a prompt is held and no `until` is known" | "While something waits (a `more` it could take no message for) and no `until` is known" (8.2) |

### 15.4 Unused, and what is removed

| What | Verdict |
|---|---|
| **`busy {action}`** (`ToDaemon::Busy`, the fixture `to_daemon/busy.json`) | **Removed.** Nothing is held, so nothing says it. Kept, it would be a frame no code sends, in the fixtures that are the door |
| **The held-prompt queue** (the core's `held`, `try_held`, the "held" branch of `handle`, `held_bodies`) | **Removed.** It is the second place where a thing waited, which decision 104 ends |
| **`not_written: withdrawn`** (`Unwritten::Withdrawn`) | **Removed** with the branch of `owed` that wrote it. It was never sent; no file outside tests holds it |
| **The sentence of D10 "a refused sidecar writes no held prompt"** | **Removed** from the door (3.2): no prompt is held |
| **A fresh `owed` on a connection that stayed up** | **Unused.** The daemon sends `owed` at a binding only |

### 15.5 What does not change though one might expect it

- **No frame carries a delivery's state.** The sidecar never learns `waiting`, `handed` or
  any other state, and needs none.
- **The sidecar does not order.** It never sees two waiting deliveries, so it has no
  order number and no rule about one. An `owed` set is acted on in the order the daemon
  gave it; the close first is the daemon's rule (3.4).
- **`hello` does not carry the situation.** The first `take` follows `owed` and `events`
  on every binding; folding it into `hello` would make `hello` an ask, and a `hello` is
  also sent by a sidecar that was just refused.
- **A close is not pushed.** It is handed at the binding or at a `take`, like the rest;
  `more` is what makes that prompt. If the measured time from the user's press to the
  sidecar's act is too long, `more` may carry the stop or the close
  ([delivery.md](delivery.md) section 9); that would be one more addition.

### 15.6 The merged code of N2.1 this touches

By file of `crates/workriver-sidecar`. Complete as far as the review of this text read
the code; the build finds the rest by the compiler once the two types change.

| File | Removed | Changed | Added |
|---|---|---|---|
| `src/protocol.rs` | `ToDaemon::Busy`, with its arm in `ToDaemon::seq()` and its doc; `Unwritten::Withdrawn` | The docs of `Owed` and `Ask` | `ToDaemon::Take`, `ToDaemon::Used`, `FromDaemon::More`, `How::Refused` |
| `src/core/mod.rs` | `held`, `try_held`, `held_bodies`; the "held" branch of `handle`; the held loop in `settle_all`; the `Busy` arm of `reply_key`; the `Busy` replies of `handle` and `pump`; the branch of `owed` that writes "withdrawn" | `owed` (acts on what it has no row for; withdraws nothing); `handle` (a prompt is written when read, free or not: decision 116); `can_write` becomes the `free` that a `take` states | The `take` at each moment of 4.4 |
| `src/core/facts.rs` | The calls of `try_held()` in `up()` and at `Fact::QuotaBack` | Both send a `take` instead; `Fact::Refused` gives `How::Refused` (it gives `InDoubt(NoEcho)` today); `Fact::Withdrawn` of a request with an answer written gives that answer `How::Refused` | `used`, once per prompt, from the new fact |
| `src/core/notice.rs` | The file: it moves to `src/notice.rs`, at the crate's root | — | — |
| `src/notice.rs` | — | — | The one decoding of a row (4.2): strict and typed; the notice of a `used` row |
| `src/adapter.rs` | — | The doc of `Fact::Echo` ("in any of its ways" goes: the item alone) | A fact for the model's first output of a harness turn |
| `src/file.rs` | The in-place additions to a format-1 file (the `raw` column), and the reader's look for that column; `recorded`, `recorded_at`, `recorded_for`, `RecordRead` | `FORMAT` is 2, the action key `(id, generation)`; `evidence` reads that generation's row and its `used` row, each evidence by itself (neither needs the other); a row whose header cannot be read is `Item::Unreadable` | **The reader of a generation's event rows above a sequence, as notices** (15.2), through the bounded page |
| `src/testing.rs` | — | — | A line of the fake harness for the first output |

| Tests and fixtures | |
|---|---|
| Fixtures to add | `to_daemon/take.json` (free), `to_daemon/take_busy.json` (not free, a turn, an open request), `to_daemon/used.json`, `to_daemon/outcome_refused.json`, `from_daemon/more.json` |
| Fixtures to remove | `to_daemon/busy.json`, and its line in the fixtures' README |
| Fixtures renamed | `to_daemon/outcome_not_supported.json` → `to_daemon/outcome_cannot_read.json` (decision 122) |
| Fixtures added later | `to_daemon/outcome_in_progress.json`; `unknown/from_daemon_ask_without_what.json` |
| Fixtures whose meaning changes, bytes unchanged | `from_daemon/owed.json`, `owed_empty.json`, `ask_*.json` |
| `tests/core.rs` | The held, busy and withdrawn cases go; "an error reply to a prompt write leaves `no_echo` after the span ends" becomes "`refused`, at once"; new: a `take` at each change of the situation (the harness coming up among them), none while not connected, one after each `ask`; a prompt read is written at once, also when the sidecar is not free by then; `used` only for an item that starts after the echo; `used` once per prompt; a late echo after "in doubt" is sent and a `used` after it too |
| `tests/file.rs` | The case "accepted (held)" goes; new: the reader of a dead generation's rows (none, some, a torn last row, another generation's rows left out) |
| `tests/frames.rs` | The new fixtures; `busy` out |
| `tests/invariants.rs` | "No prompt while a turn runs or a request is open" stays as the sidecar's own check of `free` at the `take`; a prompt can be in a running turn when the situation changed after the `take`, or when `owed` gives it during a turn (5.3); the test allows these and no other |
