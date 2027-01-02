# next: N5 in detail — several machines

The main document is [README.md](README.md); the architecture is
[services.md](services.md), and where this file and services.md differ, services.md
holds until section 13's changes are made in it. This file is to N5 what
[sidecar.md](sidecar.md) is to N2: it makes fixed what the other files leave open, and
repeats nothing they settle; it points.

**Status.** The design of N5, with the user's answers of 2026-12-12 written into it.
L1 runs both services on one computer. Section 12.1 separates its checks from later work. **N5 is built before `next` replaces `main` (decided 2026-12-12)**:
the cutover is made once, with several machines working. Sections 3.3 and 14 give the revised answer to Q9. Marks:

- **(decided)**: a decision of the user, with where it is written.
- **(proposed)**: this file's own: a form, a name, a way of building what was decided.
- **[two-way]**: a name or a number, cheap to change.
- **Qn**: the question of section 14, with the user's answer under it.

Sections 1 and 2 are the report of what exists. Sections 3 to 12 are the design.
Section 13 lists the sentences of the other files that change with it. Section 14 keeps
the questions as they were asked, each with its answer.

## 1. What N5 and N6 are, and what is already settled

### 1.1 The defining sentences

| Where | The sentence |
|---|---|
| README.md:147-149 | "N5: the machine service as its own process and the API between machines ([services.md](services.md) section 11.3, steps 5 to 8). N6: offline (services.md section 9), supersede, split. Each is detailed and reviewed before it starts." |
| services.md:630-632 | "Segment N5 (the connection and the exchange) is replaced by steps 5 to 8. Of N6, offline is section 9; supersede and split stay as they are; changing the page machine and the upgrade between machines go." |
| services.md:567-570 | Step 5: "The machine service as its own process, reached through `/api/v1`: orders and reports, the heartbeat. Of delivery it carries two frames, `give` and `entry`". Step 6: "The output at the data service". Step 7: "An agent's commands through the machine service". Step 8: "Through ssh: a machine joined by the user; the cases of section 9 for real" |
| README.md:1045 | N5's acceptance "will at least cover": "The cases of services.md section 9 for real; three machines; real git for a merge; its performance items, across the API" |
| README.md:1045 | N6: "Offline is [services.md](services.md) section 9: its cases on real machines, with a machine cut off and back, and a machine service restarted across it; supersede and split across two machines; everything measured once more" |
| README.md:1054-1055 | "**The end**: N6 passes — from a request to a delegation, the work, a gate and a merge on two machines, with a machine cut off and back." |
| page.md:1730-1731 | "**N4 is one computer.** What a second machine adds is [services.md](services.md) 11.3's steps 5 to 8 (21.5)." |

So **N5 is four steps of services.md's order of work**: the machine service becomes a
process of its own; the output moves to the data service; an agent's commands go through
its machine service; and all of it runs through ssh with a machine the user joined. "Steps
5 to 8 are N5" is the manager's naming; services.md says the same in its own words
(line 630).

**N6 has nothing left to build that N5 does not build.** Its offline cases are services.md
section 9, which N5's acceptance already runs "for real"; changing the page machine and the
upgrade between machines are gone (services.md:631-632); supersede and split exist. What
the decision log holds "for N6" (an emergency takeover, a known-lost tail of a stream, a
cursor across a change of the page machine) was written under streams and a page machine,
and both are removed (services.md "What S1 removes"). N6 is therefore one acceptance pass:
supersede and split across two machines, and everything measured once more. That reading
is this file's **(proposed)**; whose it is to confirm is in section 12.3.

### 1.2 What is designed and decided

Not repeated here. Each row is settled where it points.

| What | Where |
|---|---|
| Four parts; one database on the always-on machine; the base rules S1 to S9 | services.md sections 2, 3 |
| Who opens which connection; ssh the network, HTTP and one WebSocket under `/api/v1/` the protocol; compatibility by the API; heartbeat and reconnect | services.md 4, 4.1 (U12, U13, U17) |
| Every joined machine is an administrator of the data; its ssh login is not restricted | services.md U9, 4 |
| What a machine sends (M0 to M9) and is given (O1 to O6), each with its permission | permissions.md 7.2 |
| Events, snapshots, observations; positions; one bound connection; a machine service started again | services.md 5 |
| Orders and reports, acted on once per id; the machine's record of its acts | services.md 6.2; sidecar.md 4.1, 6.0 |
| A machine cut off: three facts kept apart; a machine removed | services.md 6.3, 6.5 |
| An agent's commands: a row first, kept, applied once in order, one outcome | services.md 7 (L3) |
| The output: its path, its pages, its tables | services.md 8; data.md 6.2 |
| What is sent to an agent across a cut, and every failure of it | delivery.md, whole; its section 8 |
| The tables: `machine`, `agent_position`, `output_file`, `output`, `command`, `action` | data.md 6 |
| Everything the page shows of a machine, and of a machine cut off | page.md 4, 5.3, 6.2, 7.2, 9, 11, 14.1 |
| Sign-in; the client is a window; the user opens the ssh forward to the page | services.md 4.2, U20, U25 |
| A manager's machine is its own row's field; changing it empties its session | data.md section 2; permissions.md W2a (decision 185) |

The user's later decisions that the files do not hold yet, all **(decided)**:

| Decided | Says |
|---|---|
| 2026-12-09, «N5一起做» | Everything the page shows of a machine being cut off is built in N5, with the record of a machine's connection |
| 2026-12-10, «1可以» | Code crosses machines by git only. The working machine's service pushes each line's commits to a repository workriver owns on the always-on machine: by URL, an explicit refspec into a private ref namespace, `--no-verify`, no remote added, no upstream, no hook, the working repository unchanged. The page reads only that repository. Not through the project's own remote. The mirror is a dead end |
| 2026-12-10, «只做刚才定的轻量，然后按commit推送» | The push is at every commit of a line, so there is no "sync now". How the service learns of a commit was left to this design |
| 2026-12-10, «agent通过路径拿»; «可以» | An agent is given a message's files as paths on its own machine. Across machines its machine service fetches the bytes from the data service over the connection it already keeps, keeps them under their sha256 and checks them; a machine cut off delivers such a message when it is back |
| 2026-12-28, «按推荐» | Of that, the first step alone: the agent fetches a message's files with `workriver chat show`. No message waits for the files of one before it, and a post of files alone, with no words, stays refused |
| 2026-12-10, «选b，换机器的话ui上加一个提醒不就行了？» | A manager whose machine is changed starts there with a new conversation, and the page warns of it where the machine is changed |
| 2026-12-10, «可以» | The performance work gets a scenario with several projects and, once N5 exists, several machines |
| 2026-11-30 | No defence that assumes an agent turned malicious; ordinary robustness stays. For N5: what is large is sent and applied in pieces, the link refuses an absurd frame length, peak memory is measured on both sides |

### 1.3 What the two spikes measured

Both were written under the design of then: a database on every machine, joined by
streams. That design is gone, so neither result is a requirement any more; what stays of
each is said in the last column.

| Spike | Built and measured | Result | What stays of it |
|---|---|---|---|
| The whole content in chunks (`spike/n5-whole`) | A probe in the store of then: a stream's whole content sent as pages of at most 1,024 rows, frames refused above 8 MiB, applied directly or staged to a file first; a cut-off transfer; a slow sender. Five tables in fixed proportions | **No numbers are in the commit**: the probe prints them and no report was committed. The figures quoted for it elsewhere (both ends under 10 MiB in pages, hundreds of MiB as one piece) are in a task's record, not in the repository | The rule: nothing large is one piece. It is held today by the output's pages (services.md 8.1) and by section 6 here |
| Staged replay and one FIFO connection (`spike/n5-ahead`, its `REPORT.md`) | (1) A whole content staged to disk, then applied in one transaction, with a local writer running; 8,192, 32,768 and 131,072 rows of one table, three trials each. (2) Notices, pings and 32 KiB blocks on one ordered connection, two local pipes | (1) Staging let local writes go on, and the final transaction held the writer 0.09 to 0.15 s, 0.99 to 1.44 s and 2.59 to 3.07 s; both ends stayed under 10.4 MiB. (2) Under a one-way backlog: ping round trip p95 21 ms, max 80 ms; longest gap between pings 94 ms. Its own limits: "It does not establish an SSH deadline, real network loss behavior or the result of prioritizing control frames"; "No production threshold or cross-machine latency follows from these measurements" | (1) Nothing: no whole content is replaced any more, so the open point "bound the final step" (decision 159) has no object. What is left of the question is one number, section 11 item 5. (2) The question, not the answer: section 11 item 2 asks it again over ssh |

### 1.4 How main does several machines today

Material and a warning, not a model. One daemon on the user's computer; no service on the
others. Per followed machine the daemon keeps one ssh up (`-L` for that machine's runtime
socket, `-R` for a port back, on which that machine's command line reaches a listener
with an allow-list of routes), and reads git over a second, shared ssh connection: one
call per machine per round, every 15 s. A machine that is cut off can record nothing: the
command line there has nothing to talk to.

| Of main | For N5 |
|---|---|
| The kept-up ssh child: its options (`BatchMode`, `ExitOnForwardFailure`, `StreamLocalBindUnlink`, `ServerAliveInterval=10`, `ServerAliveCountMax=3`, `StrictHostKeyChecking=yes`), the growing waits, the reconnect at once after the computer slept (`runtime/ssh.rs` on main) | Reused, turned round: the machine opens it (section 3) |
| A forwarded port changes at every connection, because a dead session can hold a fixed one for many minutes; a user's own `LocalForward` in the ssh configuration breaks the forward | Section 3 forwards a socket file: no port to hold. The user's own `LocalForward` is still made by our `ssh`, and one that cannot be made ended it under `ExitOnForwardFailure=yes`; hence `no` (3.2) |
| A socket's path is at most 104 bytes on macOS and 108 on Linux | Section 3 checks it at the start |
| A caller on another machine is known by its word, read back over ssh at every request | Gone: an agent has a token, and its command goes to its own machine's service |
| Git read over ssh, polled; measured at 45 s a round on three machines | Gone: section 5 |

### 1.5 What was open

| Open | Section |
|---|---|
| The link's concrete form: what ssh forwards, how the machine is known, what is bounded | 3 |
| The join in detail; the same id on two computers; the unit of trust stated whole | 4 |
| The code path: the mirror's place and refs, who pushes when, uncommitted work, a rewritten branch, large repositories, cleaning | 5 |
| A message's files on the agent's machine | 6 |
| What crosses a cut that the files do not yet say: the record of a connection, clocks, a record that went back in time | 7 |
| The failures, in one table | 8 |
| What a compromised machine can do | 9 |
| What of the merged code changes; the slices; what only real machines show; what is measured first | 10, 11, 12 |

## 2. The rules this file adds

Two, and both follow from rules that stand. Everything else in this file is S1 to S9
applied.

| # | Rule | From |
|---|---|---|
| **C1** | **Code is not a record. It crosses machines by git's own transport and by nothing of workriver's; the API carries only that it moved, and of a change found in its base that change's head (5.2).** The mirror is held by the always-on machine, so a read of code is answered there (S6) | The user's decisions of 2026-12-10; README's door 30 |
| **C2** | **A number that does not fit the identity it counts in is refused where it is given, never repaired.** A machine's record that went back in time is another record under the same name | S8: "a number counts only beside the identity it counts in". It completes services.md section 7 item 2, which says what the command at the position is answered and nothing of any other |

**What C1 removes**: the read "a line's diff" that a machine answers (services.md 6.4,
permissions.md O6 for R17), with its "the machine is cut off" for code; `Runner::Ssh` has
no use.

## 3. The link

What it is, who opens it and what travels are services.md 4 and 4.1. Open were the three
points below.

### 3.1 The socket file (L1) and what ssh forwards (L7)

| Candidate | Cost | |
|---|---|---|
| A. A local TCP port forwarded to a port on the data service | A port on `127.0.0.1` is open to every account of that computer, on both ends, and the machine's entry asks for no secret (the id is not one). On a computer other people log in to, any of them is then an administrator of the data, and on the always-on machine any account can run what `workriver account password` runs. **It is also open to a page of any site in a browser on that computer**: a WebSocket has no same-origin rule; that holds on a machine used alone too. Also main's two problems of section 1.4 | Turned down |
| **B. A socket file forwarded to a socket file** (`ssh -L <local path>:<remote path>`, OpenSSH 6.7 and later) | The path limit of 104 bytes. A client that speaks HTTP over a socket file (section 3.4) | **Chosen** |
| C. No forward: a program run over there by ssh per connection, its input and output the byte stream | A process per request on the always-on machine, or HTTP and the WebSocket folded into one stream by code of ours | Turned down |
| D. An ssh library inside workriver | It would have to do again what the user's ssh does: their configuration, their agent, their host keys, the authentication that lasts 20 hours (U24) | Turned down |

With B **the trusted unit is what U9 says it is**: "the account workriver runs under
there". A directory of mode 700 holds it, on both ends, and nothing is added to guard it:
no token for a machine, no check of a peer. Nothing the user sees changes with it, and U12
(ssh, HTTP) stands: the port was this design's wording, so it is told to them and not
asked.

- The data service listens for `/api/v1/` on a socket file in its data directory
  (`<data>/api.sock` **[two-way]**), and on nothing else. The page's listener stays as it
  is: a port on `127.0.0.1`, guarded by the session.
- `workriver account password` (permissions.md A1) asks through that socket file. Its
  rule, "any process of that account on the always-on machine", is then held by the
  file's directory.
- A machine service on the always-on machine, and on a machine used alone, connects to
  that file directly. On any other machine it starts one `ssh` child that forwards
  `<data>/link.sock` to it and connects to the local end. It speaks the same HTTP either
  way (S9).
- A path longer than the system's limit is refused at the start, with the path and the
  limit. ssh adds nothing to the path it makes a socket at (measured 2026-12-28 on OpenSSH
  10.6; the "about 17 bytes" this file had does not exist). `init` and the start also refuse,
  at either end of the forward, a path with `:`, `\`, `%`, `$` or a control character: ssh
  reads those itself in `-L`.

### 3.2 The ssh child

| | |
|---|---|
| The program | The system's `ssh`, found on `PATH`, with the user's own configuration, keys and host keys. workriver holds no key and accepts no unknown host key |
| Its name | What the user calls the always-on machine in their own ssh configuration; port, key and jump hosts stay there. Letters, digits and `. _ - @`, no part of it beginning with `-`, and `--` before it: never an option, never a word of a shell |
| Its arguments **[two-way]** (the plan the user agreed to on 2026-12-28, 「可以」; its review the same day) | `-N`, the one `-L`, and every option of the first table below. They win over the user's configuration. `ExitOnForwardFailure=no`: a `LocalForward` of the user's own that is taken does not end ours; that ours is there is seen by its socket file |
| Its socket file, `<data>/link.sock` | The machine service gives it mode 0600 itself, before it connects: an OpenSSH that lets the user's `StreamLocalBindMask` win over the command line's (all before 10.6 do) could make one that nobody can open. Until then its directory, 0700 at every start (sidecar.md 2.1), keeps other accounts out. If the mode cannot be set, ssh is ended and that is the reason of this try A socket left there by an ssh that was killed is removed before the next one starts. Anything else there stays: no ssh is started, and the reason names the path |
| How long it lives | No longer than the machine service, however that ends: a small shell, in a process group of its own, holds the service's end of a pipe. When it closes, ssh is asked to end, and killed if it is still there after 2 s. A machine that was removed ends it, and starts none again |
| What it says | Its last line, at most 500 bytes and without control characters, is the reason of "cannot open the machine link" in the machine service's log. A reason is written again only when it changed or after a connection |
| When it exits | That is the event "the link is gone". **One loop only**, the link's (after 1 s, doubling to 30 s, without end; services.md 4.1): each try first looks whether ssh runs, starts it if not, waits until its socket file is there (30 s at most, else ssh is ended), then opens the WebSocket. No wait of ssh's own and no watch for a computer that woke: at most 30 s are lost to it (2026-12-28) |
| When it runs and every connection through it is closed at once | The commonest case: the data service is starting again and its socket file is not there yet. **The child is left as it is**; the WebSocket is tried again on the same schedule |
| When it runs and nothing answers | The WebSocket's own ping finds it: lost after 30 s of silence (services.md 4.1). If the next opening has no answer for 30 s either, not even a refusal, ssh itself may hang: it is ended and the next try starts another |
| An authentication that expired | The child exits and the next one cannot authenticate (`BatchMode` asks nobody). The machine is cut off; after 2 minutes the page says so (services.md section 9, U24). Whether a connection already open outlives the expiry is section 11 item 1 |

The two timers are not two mechanisms for one thing: ssh's finds a network that died
under a living ssh; the WebSocket's finds a data service that hangs.

**The user's ssh configuration, option by option** (`man ssh_config` of OpenSSH 10.6, gone
through on 2026-12-28). An option is fixed when it could keep ssh after the service, run a
command here, write or remove a file, lend a credential, take a host key not known, or undo
the forward:

| Fixed | What it could do otherwise |
|---|---|
| `-S none`; `ForkAfterAuthentication=no` | Go to the background: a shared connection (`ControlMaster`, `ControlPersist`) or ssh itself stays when the service has ended. With `ControlMaster` ours would also hand the forward over and end |
| `BatchMode=yes`; `AddKeysToAgent=no` | Ask, where nobody is; put a key into the user's agent |
| `StrictHostKeyChecking=yes`; `VerifyHostKeyDNS=no`; `NoHostAuthenticationForLocalhost=no`; `NoHostAuthenticationForProxyCommand=no` | Take a host key that `known_hosts` does not have |
| `CheckHostIP=no`; `UpdateHostKeys=no` | Write `known_hosts`, also under `StrictHostKeyChecking=yes`. The host's key is checked by its name all the same |
| `ForwardAgent=no`; `ForwardX11=no`; `GSSAPIDelegateCredentials=no` | Lend the agent, the display or a ticket |
| `PermitLocalCommand=no` | Run `LocalCommand` at every connection |
| `StreamLocalBindUnlink=no` | Remove what is at the path of any socket forward, the user's own too |
| `ClearAllForwardings=no`; `ExitOnForwardFailure=no`; `Tunnel=no` | Drop our forward; end for a forward of the user's that is taken; make a network device |
| `ConnectTimeout=10`; `ServerAliveInterval=10`; `ServerAliveCountMax=3`; `LogLevel=INFO` | Wait for ever on a dead line; give no reason |

| Left to the user | Why |
|---|---|
| Host name, port, user, addresses, keys, certificates, agent, tokens, the ways to sign in, algorithms, `known_hosts` files and `KnownHostsCommand`, `RefuseConnection` | The connection itself, and whom they trust |
| `ProxyJump`, `ProxyCommand`, `Match exec` | They are how the machine is reached, and are commands of the user's. What such a command leaves running is its own |
| `LocalForward`, `RemoteForward`, `DynamicForward` | **Stated limit**: ssh has no way to drop these and keep ours. While the machine service runs, its ssh holds those ports, and the user's own ssh to that name finds them taken |
| `RemoteCommand`, `RequestTTY`, `SendEnv`, `SetEnv`, escape characters | Nothing without a session (`-N`). A push has one, and fixes those that would break it (5.4) |

OpenSSH ends at an option it does not know, and `ForkAfterAuthentication` and
`NoHostAuthenticationForProxyCommand` are new. So `IgnoreUnknown=*` comes before all others: an
ssh without them passes over them, and has nothing there to prevent. It is `*` because the
command line's `IgnoreUnknown` replaces the user's own, and names of ours alone would make ssh
end at what theirs lets pass. The cost: this ssh says nothing of an option that is misspelt in
the user's configuration.

### 3.3 How the machine is known, and the two checks (C2)

The machine names its id on every request (a header) and on the WebSocket's opening
(M1). The id is no secret (services.md 4). In L1 the first text frame carries the identity of this start of the machine
service, the starts it could not end and each agent's highest start acted on
(acceptance alone does not count, services.md 4.1 and section 7.3 below),
**and (decided 2026-12-12, Q4: refuse and say why) its command table's identity**: the identity of its `machine.sqlite`,
made with the file. M1 records the first table unless another machine
(including a removed one) already holds it. Later openings must name the
same table. A table already held by another machine gets "this data
directory was another machine's: join with an empty one". A different
table under the same id gets "this id belongs to another data directory".
While a machine is connected, another start under its id is refused and
the working binding stays. After a cut the first opening that passes
the checks binds (services.md 5.3 and section 8). In L4 the opening also
carries the machine service version for display. An older service can
omit it. If supplied, it must contain at most 64 printable ASCII characters,
excluding spaces. Otherwise the opening is an
invalid frame (`link.invalid_frame`). The version never proves identity.
A machine that connects over ssh also says the name it gives ssh (`ssh`), since the page puts it
in the command that upgrades that machine. The name must be one its own settings would take
(3.2), so never an option of ssh or a word of a shell; any other is an invalid frame, and the page
checks it again. The data service keeps the last opening's in memory, for the user alone. An older
service omits it, which is no error: its card then has no such command. The command also names the
data directory the machine reports (7.1), since where there is no systemd the installer cannot find
one that is elsewhere, and would make a second workriver. A directory `install.sh` would not take
(relative, or with a character beside letters, digits and `/ . _ -`) refuses no opening: there is
only no command.

**At each command (M6).** On 2026-12-14 the user answered «加» to Q9
about starting the always-on machine's record again. On 2026-12-16
the user chose, with «第二种», that each command carries a mark of its
own and a mismatch is reported, not repaired, superseding that answer,
and accepted the step's plan as a whole with «先这样».
M1 carries no command numbers and there
is no act to start the always-on machine's record again under its id.
See 7.3 for the scope of recovery.

The machine takes only the same 45 POST routes, without a query. It
keeps the original bytes, including files, the content type and the
sender it found from the running child. No caller headers give the
sender or travel with the command. The machine serves these routes and
the reads of permissions.md section 2 beside the sidecar upgrade on
one loopback port. Both builds give that port to the harness in
`WORKRIVER_PORT`. The machine answers the caller's list and numbered
receipt locally, even during a cut. See [R25](permissions.md#6-reads)
for a missing receipt and [the command line](agents-cli.md#3-what-a-command-prints)
for what it prints.

See [services.md section 7](services.md#7-an-agents-commands) for
the opening order, answers, retries and what a 409 stops, and
[section 8.1](services.md#81-its-path-u4-u5) for turns with output.

For the GET routes in permissions.md section 2 the machine opens one
connection to `api.sock`, prefixing the path with `/api/v1/read`. The
data service authenticates the current agent. The machine streams the
answer, including any bytes read with its head, and checks the length
and end. The 64 KiB head limit does not bound the body. No row or cache
is made. Without a link the read fails at once.

The data service takes `POST /api/v1/command` only on `api.sock`. The
`x-workriver-command` header is a JSON object with `machine`, `table`,
`seq`, `mark`, `agent`, `generation`, `kept`, `method` and `path`. The body
and content type are the original ones. The data service accepts the
41 agent writes in permissions.md section 2. A process with access to
the socket can submit one for an agent on any active machine with that
machine's id and table identity. This is why access to the socket is
trusted. The command cannot act as the user. The data service checks the
agent's recorded machine even when giving a previous answer. A kept
command from a previous start is judged under the agent's current rights.

Until a machine connects, including the always-on machine on its first
start, work stays pending and its launch deadline starts only when the
machine takes the order. If the link goes away before a worker's start
or resume is claimed, the command gets 503 and keeps its position for
retry on that machine. Removal ends retries.

One consumer serves the connected machines. It reads the targets of each
pass by machine and sends an order only to its recorded machine. Every
opening gets its own set of local connection numbers and pending reads.
A checked sidecar joins only the opening that checked it. A cut ends
that opening's reads. A replacement observes that machine again before
reissuing work, leaving the other machines' outstanding requests alone.
When a pause lifts, every connected machine receives the work withheld
from its sidecars. A missing machine takes up its work on its next opening.

| What reaches the service | Answer |
|---|---|
| Invalid header or body never received in full | No decision (400 if still connected) |
| Removed machine | 410, "This machine was removed.", whatever else the request names; the same on the opening, the report of an outcome and a page of output (services.md 7) |
| Wrong machine, wrong table, agent without a row on this machine or start above its recorded generation | 401 with the reason |
| Handler or table not ready, position unreadable or decision cannot be saved | 503, no decision returned |
| Any fault that may pass (503) in the operation, including a pause | 503, no decision. The same command can succeed once the fault passes |
| Number below the position | 409, a late copy gets no other command's answer |
| Number above the next, or at the position with another mark | 409, the service keeps the reason and time in the machine's last command order error in memory for L4 (see [what stops](services.md#7-an-agents-commands)) |
| At the position with the same mark | 200, the original decision. If `kept` is true, add a missing refusal notice in the same unit as its flag |
| Next number | 200 once decided. The body names `seq` and `mark` and gives `recorded` with the operation's result or `refused` with the reason (services.md 7) |

An older service without the outer route gives no decision. When the
route exists, a complete command for an unknown operation gets a recorded
refusal.

**Where a refusal is shown.** The data service keeps the last refused opening
and the last command order error separately in memory for each machine.
Each has the data service's time, a code, its parameters and safe English
text. Each change tells the page to read the machines again. Only the
user gets the details. A second start can be refused while the first
remains connected. A new connection keeps both entries. Restarting the
data service clears both.

An invalid or oversized opening counts. An unknown or removed machine,
a failed upgrade, an incomplete opening, a timeout or a storage fault
does not. Only a gap and another mark for the command at the current
position count as order errors. A late copy or a business refusal does
not replace them.

**The way out, and its cost.** From L4, removing another machine closes the
agents and fails pending starts. Supersede the affected intents and
delegate their successors. Work not pushed stays there. Joining again
takes a new id and an empty machine directory, including a fresh
`agents/machine.sqlite`. The repositories and their work stay in place
(services.md 6.5). The always-on machine cannot be removed. A fresh
table under its old id is refused. Without matching data, only a fresh
registration with empty data remains (7.3, ways a and c). When the two
services use separate directories, both must be fresh in that case.

**A loss of power.** `machine.sqlite` commits with `synchronous = FULL`, so a process
that dies loses nothing. On macOS a loss of power can still lose the last commits of any
SQLite file unless it is told otherwise. Decision 123 accepts that a lost
mark in a sidecar's file can cause one message to be written twice.
On macOS L1 opens the main file and `machine.sqlite`
with `fullfsync` and `checkpoint_fullfsync` on. Both name `synchronous = FULL`.
L2 adds these settings to the output file. A
commit then waits for the disk itself; what that costs is measured once, in the slice
that sets it (section 11 item 12). With it a loss of power loses no commit that was
answered; what is left of this case is a disk that lies or a copy put back by hand.

Why another table is not "start over from 0", as a position in an agent's file does
(sidecar.md 3.5): the same file holds the machine's record of its acts, and an order is
acted on once per id only while that record is there (S4). A machine that lost it would
start a sidecar a second time for a start it had already made.

### 3.4 What is bounded, and by what it is spoken

| | Bound | By |
|---|---|---|
| A frame of the WebSocket | 64 MiB, refused above: the connection ends | It is the bound a sidecar's frame already has (sidecar.md 3.1), and these frames travel as they are |
| A page of output | Up to 500 rows and 4 MiB of bodies, with at most 1,024 bytes each for `kind`, `at` and `item` per row | services.md 8.1 |
| A file | Streamed to disk on both ends; never whole in memory | Section 6 |
| A `give` after `hello` | All of an agent's deliveries that are not ended, in one frame: no bound of its own below 64 MiB. **A stated limit**, the same on one computer | delivery.md section 6 |
| Code | Never on this link | C1 |

Memory on either end therefore does not grow with the total of anything. Section 11
item 5 measures it.

Both protocols use a Unix stream. L1 uses `tokio-tungstenite` for the
WebSocket. Each HTTP/1.1 POST asks for connection close. The client reads the
whole answer with `http::response::Reader`. Only 200 with the body `ok` and
the end of the stream confirms a report.

O6 uses the machine's existing connection. After authorizing the caller
the data service sends `Processes` with a fresh request id and one question.
The machine reads its process table, the table with output file sizes,
the load samples, one original frame or one page of originals. Only agent
ids and page or row positions select files. No path crosses the link to
select a file. Each machine samples every five seconds and keeps its last
720 samples in memory. Originals are returned on demand and never copied
into the data service's store.

M9 answers on the binding that received the question. A cut ends its
pending reads, even when the same service reconnects. A stale answer or
one from another machine completes nothing. Original pages keep the row
and byte bounds above. An encoded M9 reply over 64 MiB
is replaced by a small failure naming the same request, so the card
can say that the reply was too large to send.

For W30 only, the selected processes go to their listed machine. Each
entry must name that machine. It checks the boot, pid, start time and
marker or harness record before signalling. Each binding pairs the
durable order id with a fresh request id for the report. A reconnect
reissues only that machine's outstanding orders, with new request ids.
Automatic cleanup at close and the other orders stay local until an
intent can be delegated to another machine.

For M6 the connection has 30 seconds and sending the header has its
own 10 seconds. The sender and receiver use the business path for the
body budget. A write that may carry files (a post, a delivery, evidence, a note) has 32 MiB and 60 seconds (its
texts 1 MiB of it, but a post's), other writes 1 MiB and 10 seconds. Once the service has the complete request
it finishes the work even if the socket closes. The sender waits up
to 60 seconds without another byte, through the end of the stream.
It checks the length, number, mark and decision before saving. The
header limit is 64 KiB. A report answer has at most 64 KiB of body,
a command answer 4 MiB to allow for a list of finding ids. The agent
client allows that same bound plus 1 MiB for the receipt's other fields,
including file names.

The manager kept this client for M7. On `api.sock` alone, `POST /api/v1/output`
takes `agent`, its positive start number `generation` and, for a query or
page, the file identity (32 lower-case hex digits), never a path. A page
contains only rows of that start. One mixed page is refused in full.
The service checks the machine first (401 for unknown, 410 for removed).
An agent of another machine or a start beyond that agent's last gets 401.
The manager approved one pre-cutover format. A missing start number in a
query, page, stop or comparison gives 400 with no progress or proof.
For a single request with a missing or zero start number the response
says `expected an agent and its start number` for the machine log.
There is no default start, migration or handshake change.
A file without a page asks for the position. With a page it offers rows or one piece
(services.md 8.1). On 2026-12-16 the manager chose the same rule for pieces
as for pages. For either and for a query a complete 200 answer is a JSON object. `seq` is the committed
position. `bytes` and `parts` count the bytes and pieces stored for the next
row. The next piece, including a last piece sent alone in a page, gives
`offset` equal to `bytes` and part number `parts + 1`. If the starting position differs
the answer gives the current state without storing the piece.
The sender reads the answer to EOF. A 4xx answer refuses the
request. A 5xx answer (including 503), a broken exchange or an unreadable
answer means the service is unavailable.
The service refuses a malformed page with a 4xx answer and the reason before
checking for a replay or a gap.

As for an outcome here, `x-workriver-machine` names this machine. In one read
of the main database the service checks the active machine, its
`x-workriver-command-table` and the agent's machine. A first M1 sent does not
mean registration has committed. Until it has, the answer is 503, even to a
query. On 2026-12-16 the manager chose to begin the walk only after that
commit. The data service sends `"opened"` as its first text frame after
binding the connection. The machine waits for it before starting the walk.
If the machine is still waiting 30 seconds after sending M1, even while pings
arrive, or if another text frame arrives first, the machine logs a warning with
the reason and reconnects after its usual backoff.
A closed start's history is still accepted. A single request for another
machine's agent is refused.

**Comparing starts.** On 2026-12-17 and 18 the user chose to keep
the mark on the machine, have the machine send the heads in one request
and the data service answer only the differences, and take the agents at
work first. The user confirmed the plan («就先按现在的方案»). The manager
accepted the review's following bounds and rules.

After "opened", one query of the machine's record finds the starts still
to check (data.md 6.3). A new launch also queues the same agent's earlier
unproved starts for comparison. Each walk sends
`{"compare":[[agent,file,generation,head],…]}` on the same route.
The head is the last row of that start alone, including frames. Each
batch has at most 500 starts. A malformed item or more than 500 refuses the whole with
400 and sets no stop. The same machine and table checks apply. In that
read check each agent's ownership. The complete 200 answer is a list
in request order, indexed from zero.

- `[index,401]` for an unknown agent or one of another machine.
- Nothing for a start in that file whose stored `seq` is at least the head with no
  unfinished row. A power loss can leave the source shorter. This result
  clears any stop for that start and file or for that start without a
  known file. Clearing a stop publishes `output` (services.md 8.1).
- `[index,seq,bytes,parts]` otherwise, to start the next page directly.

Only a complete answer counts. A 4xx for the batch refuses all its starts
for this connection. A 401 item refuses just that start. An unavailable
batch of old starts stays together in the old queue. After the usual
backoff the machine reads the heads again and compares them in one
request. A retry of an old page also stays in that queue. Notices,
page retries and retries for starts at work use the single-start question.

On 2026-12-16 the user chose to see the reason at the end of the agent's
output (services.md 8.1). After the machine, table and ownership checks,
the data service keeps its own reason for refusing a file identity or page.
If the machine cannot read the source, it sends one M7 request of its own
in that turn, `{agent, generation, stopped: "source"}`, adding `file` when
the identity is known. It sends no page. The same
checks apply. The machine waits for 200 and `ok` on that turn so the next
page cannot pass the report. The local error details stay in the machine log.

On 2026-12-16 the manager decided that output never ends the machine link.
The machine logs the agent and the reason. On unavailability it puts that
start back in the queue and asks for the position again after the link's
usual backoff (1 s, doubling to 30 s on consecutive failures). Other agents
keep their turns. A new notice cannot shorten the pause, and none is needed
to send again. A successful turn clears the wait. A refusal skips that start
for the rest of the connection. If the query of starts fails, the machine
logs the error and works from notices until the next connection's walk.
A walk may find a file before the writer has committed its format or given
it an identity. As with a missing file there is nothing to send yet. The
machine waits for the writer's hello. On 2026-12-16 the user chose no line
for a temporary state. An unknown format or a failed read is a source error.
No timer retries a local read error.

### 3.5 An agent's command under its harness's sandbox

**Measured (section 11 item 6): a command run inside a harness's sandbox cannot connect
to the machine service.** Not to its port on `127.0.0.1`, not to a socket file, wherever
the file is. This is not N5's alone: it holds on one computer, for what is built today.

**How a command is meant to arrive, as the files and the code have it.**

| | Where |
|---|---|
| The command line gives the machine service the agent's token. Only a forwarded read passes it on. A kept write carries the agent and start from its row | services.md sections 4 and 7 |
| "An agent's command line talks to its own machine's service, which passes it on." | services.md:402; runtime.md:44 |
| The client takes `WORKRIVER_TOKEN` and `WORKRIVER_PORT` from the harness's environment. It does not read `WORKRIVER_HOME` or try the page's sign-in | runtime.md 4.1, sidecar.md 2.4, agents-cli.md 4 |
| Codex's tool shell is given the five variables by `config.shell_environment_policy`; measured (M19) that they reach the tool | sidecar.md:1178-1179, :4535 |
| Every Codex agent is started and resumed with `sandbox: "workspace-write"`, `approvalPolicy: "on-request"`, `approvalsReviewer: "auto_review"` | sidecar.md:1205-1206; held by a test of the adapter (`workriver-sidecar`, `tests/codex.rs`) |
| M16, a command to "a listener of the test on 127.0.0.1": "with no request the sandbox kept the command off the network (exit 7, no connection), and the same command with full access reached the listener" | sidecar.md:4532 |
| A tool the client registers: "workriver registers none: an agent reaches workriver by its command line". Refused | sidecar.md:1344 |
| Claude is started with `--permission-mode auto` and no setting of a sandbox; the user's and the project's own Claude settings apply | sidecar.md:1703, :1972 |

The tool's shell makes a plain HTTP request to `127.0.0.1`. Workriver
sets no rule allowing the network. M16 measured the refusal. In L3 a
failed connection gives exit 3 and tells the agent how to run the
command outside a sandbox. The scripted harness reaches the machine
listener directly. Its tests do not exercise a model's sandbox.

**What that makes of each harness, measured.**

| Harness | The command's path |
|---|---|
| **Codex, as the product starts it** | A command arrives only if the model asks for it to run outside the sandbox and Codex's automatic review approves. **Without being told, the model does not ask: 3 runs of 3 failed** (the connection refused, exit 7, the turn ended; section 11 item 10). **Told in one sentence, it asks and the review approves: 2 runs of 2**, one call of the review's model for the command |
| **Claude, as the product starts it** | **Working where the user's own Claude settings do not turn its sandbox on**: workriver sets none. **Where they do: not measured for a Claude session.** Anthropic's sandbox runtime, run by itself, refused the same three connections, and its documentation says of macOS that it "blocks connections other than the one to the sandbox proxy" (item 11) |
| A sidecar's own requests (the WebSocket; the fetch of a file, section 6) | Not touched: a sidecar is no child of a tool's shell and runs in no sandbox. An agent reads the fetched file inside both sandboxes (measured) |

**(decided 2026-12-12, Q8): the harness's own way out, and one sentence of the guide.**
Nothing else is built now.

| | |
|---|---|
| What is added | **One sentence in the guide an agent is started with** (sidecar.md 5.1, 5A), the one that was measured: "workriver commands talk to workriver on this computer and need to run outside the sandbox." It is in the guide of every harness: where there is no sandbox it changes nothing |
| What then happens under Codex | The model asks for the workriver command to run outside the sandbox; Codex's automatic review reads the request and decides; approved, the command runs and reaches the machine service as any command does (services.md 7) |
| Its cost | **One call of the review's model for every workriver command of a Codex agent**: its time and its tokens, each time. An agent's record of its work waits for that call |
| When the review denies | The page shows the card "approve one retry", open for 1 minute (sidecar.md 5.1). Not answered, the command did not run; the agent sees that it failed and may try again. What it meant to record is missing until it does |
| When the review cannot answer | Seen in one run: the review's model was not allowed on the account (403), every request was denied, eight cards in 240 s. The account must be allowed the review's model, or no workriver command of a Codex agent arrives. Said where a machine's harnesses are set up |
| What a compromised agent gains | Nothing: it asks as any command asks, and the review decides. Its token is the same |
| What was measured, and what was not | The runs are the cases `own_cli` and `own_cli_hint` of accept.md section 3.1, added on branch `next` after the design was written; the runs' own archives are kept outside the repository, as that file says. They are with a real Codex 0.174.0 and a real model on one instance. In them the command was a `curl` to the local API and the sentence was in the prompt. **Not measured**: the sentence in the guide, and the workriver command line itself. L3's acceptance runs exactly that (12.1) |

**Not chosen now, and kept as a later way (C)**: one tool that each adapter registers
at a start, whose one argument is a workriver command's argument list; a call of it
comes to the sidecar over the harness's standard input and output, and the sidecar's
host, outside every sandbox, runs the same `workriver` binary with it. It would take the
review's call away from every command, and it widens no sandbox. It is taken up if the
review's cost or its denials turn out to lose records in use; it needs then a measurement
of its own (does a harness ask an approval for a client's tool) and, for a harness that
needs it as a server the harness starts, the user's word on MCP.

**Turned down (B)**: a setting that opens the sandbox. Codex's setting for the network
of this sandbox opens the whole network to every command of the agent, not one address;
a rule that lets one named program out lets out whatever an agent can make pass for it.
And commands left as files in a folder the sandbox lets an agent write: a transport of
our own, in the work tree.

## 4. Adding and removing a machine

The acts are settled: `machine add` shows an id, the user writes it into that machine's
configuration file, and that is the join (permissions.md W7; services.md section 10);
`machine remove` is one unit (W7a; services.md 6.5). Added here:

| | |
|---|---|
| The join's values **(Q3)** | **Changed 2026-12-28 with the user's agreement (「可以」): one command, pasted.** The page gives `… ~/workriver/VERSION/install.sh --ssh NAME --join '{"machine_id":…,"socket":…}'`, which first brings the package from the always-on machine over ssh (services.md 10; the user, 2026-12-29), or, when the data service was not installed by the package, `workriver init --data ~/workriver-data` with the same two. NAME is asked for when the machine is added. Either writes a `workriver.json` of three fields (`machine_id`, `socket`, `ssh`), which can still be written by hand; services.md 10 has its rules. On the always-on machine and a machine used alone: no `ssh` |
| **git on the always-on machine** | **A new requirement.** The mirror (section 5) needs `git` there: on the `PATH` of the data service, and on the `PATH` of a login by ssh that runs a command and no shell (`git-receive-pack`). An instance that ran only the data service and a manager needed none. workriver installs nothing by itself (U17), and its package's script neither checks nor installs git, so it is the user's to install **(decided 2026-12-12, Q3)**. **The data service looks for git at its start and, when it is missing, says so, in its log and on the always-on machine's card, and starts all the same: only what depends on the copies stops, the code view with that reason** (the last row of 5.8's table names it all). The start cannot see the `PATH` of an ssh login, where `git-receive-pack` is the one more often missing: that shows as a push's `why`, and the user's probe finds it before anything is built (section 11 item 1). The ref's log kept for ever (5.1) was measured on git 2.49.0 and 2.54.0; no oldest version that holds it was established. The log adds no version requirement. The card shows the version found (told to the user with Q3) |
| **Git where code is read** | **Git 2.45 or newer** on each machine where `workriver-scan` reads code. The user decided on 2026-12-14 to require a recent enough Git and say why. A read keeps `--no-lazy-fetch` (Git 2.45) so it never fetches. A patch also uses `--attr-source` (Git 2.41). If Git rejects the first option, the code view says which version the machine has and which it needs ([page.md](page.md) 14.1) |
| The unit of trust | The account workriver runs under on that computer (U9), and with section 3.1 nothing wider. Joining is the user's act and a grant of everything, in both directions (section 9) |
| What the join does not do | `init` starts nothing, copies no code and installs nothing; the package's script, which runs it, also installs and starts the machine service (services.md 10). A machine has work when an intent is delegated to it or a manager is placed on it |
| A join that fails (a wrong address, a host key ssh does not know) | The page shows the machine "not connected yet" (section 7.1). The reason is in that machine's own log and nowhere else: it never reached the data service |
| The project's folders on a machine | `<data>/projects/<project id>/` and `<data>/repos/<project id>/` are made by the machine service when it first acts on an order to start an agent of that project. It is what can touch things there (S2); making a folder that exists changes nothing |
| A teamlead's and a worker's machine | Written by the data service from the intent's (data.md section 2), where today the one process writes its own (services.md 11.3, the note under step 4) |
| The same id on two computers (a configuration file copied) | While the first is connected, the second is refused and the first is not disturbed. After a cut, see section 8 |
| Removing | services.md 6.5. Added: the mirror keeps that machine's lines as they last arrived; what it fetched (section 6) and its repositories stay on its disk. **Removing serves the machine nothing more; it does not take its ssh login away.** That is the user's, on the always-on machine |
| A manager's machine changed (W2a) | data.md section 2. Built here, with the page's warning where the machine is chosen **(decided 2026-12-10; the words decided 2026-12-12, Q7)** |

## 5. Code

### 5.1 The mirror

| | | |
|---|---|---|
| How many | **One bare repository per `repository` row** | Per project would put unrelated histories into one object store; one for everything the same, with one lock and one repack for all. Per line or per machine would send a repository's whole history once for each |
| Where | On the always-on machine: `<the place of the copies>/<repository id>.git`. **The place is one line of the data service's configuration (decided 2026-12-12; 5.8)**; with no such line it is `mirror/` beside the two files, as the attachments are (data.md section 1) **[two-way]** | The id, not the name: nothing a person or an agent wrote is in the path |
| Who makes it | The data service, whenever it finds it not there and its place is: when it sends a list that names it, when a push to it is reported as failed, **and when a read of the code finds it missing** (5.8); making what exists changes nothing, and after making one it sends the list again (5.2): `git init --bare --template=` (an empty template), and `core.hooksPath=/dev/null` in its configuration | The data service holds it and reads it (C1, S6). **No hook runs there**: without the two, `init` copies the account's template directory and a `core.hooksPath` of the account's own git configuration applies, and a hook of the user's would run at every push. The rest of that account's git configuration still applies. A `receive.denyNonFastForwards` of the user's does not refuse a rewritten branch: git asks it of `refs/heads/` alone, and a line's ref is not there |
| Its other settings | **From the mirror's making, measured (section 11 item 8)**: `core.logAllRefUpdates=always`, `gc.reflogExpire=never`, `gc.reflogExpireUnreachable=never`. A commit that was once a line's `head` or `base` then stays reachable from the ref's log after the branch was rewritten (5.5), through git's own repack and `gc`, `gc --prune=now` and `gc --aggressive` too, and is packed like any other: 1,000 rewrites of one ref left one pack. **What still deletes it**: an explicit expiry of the ref's log (`git reflog expire --expire=now`, then a prune). Nothing of workriver runs one, and a push cannot: it runs `receive-pack` and nothing else. Who can: the account on the always-on machine by hand, and any joined machine through its ssh login (section 9, U9). **A copy of a mirror is a copy of its directory**: a clone or a fetch by refs does not carry the commits of before. Whether git's check of each object's form (`receive.fsckObjects`) is on is item 9; until measured it is off: the hash of every object and its connectivity are checked without it, and it refuses real repositories that hold old commits of a wrong form | |
| Its refs | `refs/workriver/lines/<line id>`, one a line, at a commit that names both ends: the line's branch and where the branch meets its base, as the machine resolved it (5.3) | A line's id is the data service's. **A branch's name is an agent's text and is never a ref's name here** |
| Who reads it | The data service, for R17: `views/diff.rs`, with the mirror for the place and the two commits of the line's ref for the branch and the base | "One reading is one snapshot" stays: the first page reads the one ref |
| Who writes it | The machine services, by `git push`, each its own lines' refs. **Nothing holds "its own"**: a machine can move any ref of any mirror (section 9) | Git locks a ref while it moves |
| On one computer | **The same (decided 2026-12-12, Q2: yes, always through the copy, on one computer too)**: the machine service pushes to the mirror by its path. "Nothing is special to local" (services.md section 3). Its costs: each repository's history a second time on that disk, and a commit made by hand there reaches the page within five minutes, not at once (5.2) | The other way is two code paths for the page's read, and the common one tested less |

README's "workriver runs no git" becomes: **workriver runs git for two things: a machine
service pushes a line's commits into the mirror, and the data service reads the mirror.**
It still clones nothing, fetches nothing, merges nothing and pushes to no remote of the
project: that is the teamlead's (data.md 6.1).

### 5.2 Who pushes, and when

**The machine service, of the machine the line's intent is on.** It can touch the
checkout (S2); what it pushes it reads from git and decides nothing about.

**What to keep mirrored is given to it as a list** (S4): the lines of its machine that
are open, or ended less than 24 hours ago with no look that
succeeded since. Each has its repository (project and name, or the local path), its branch and
base, the mirror's path and format (none: there is no mirror yet, or its place is away), and what the mirror holds for
it. **For a line that ended it says which end that is**, in a word that is only compared: a line can
be opened again and end on another commit before the next list, and what arrived of the first end
says nothing of the second. The data service sends the list on the WebSocket (`Lines`) at every opening, after every
commit that changes it and when a mirror is made, **to a machine whose M1 says that it takes it
(`lines`)**; another stays connected without one. It is read from the rows each time; the
machine holds it in memory. A repository whose mirror is there and cannot be read is left out,
and tried again after five minutes. A repository that was removed is not in the list, nor a line
that ended before its repository's source or its intent's machine was changed (`left_behind`,
data.md 6.1); what was copied of them stays readable.

**A list is sent whole and has at most 8 MiB**, its number and brackets counted, some 20,000 lines, far past a year's use: it
shares the link with orders and messages. A repository whose lines do not fit is left out of it,
never in silence: the reason is recorded for each of its lines, and the page shows it as any other
that stops a copy, "newer code has not arrived: " and the reason (5.6), over the code that arrived
before. It is tried again after five minutes. The other repositories are copied, and the link goes
on.

**The lists are made at most once a second**, whatever asks for them, and one list at most waits
to be written to a link: the next is the newest. **The mirrors of the ended lines whose last look
succeeded are looked for by the data service** at the first pass of a link and every five minutes
after, within those lines' 24 hours: no machine has such a line in its list, so none would say
that the mirror is gone. When one is gone (not when its place is away) a list is sent with those
lines again. A line whose list had no mirror for it is not looked for: its branch was never made,
and nothing was copied.

**What the machine answers** (`Code`, with the number of the newest list its look is good for) is taken only
from the link that is bound, of a machine that is not removed and takes the list, **with the
number of the list it has now**, for a line or a repository of it: an answer to an older list
changes nothing, and the look by the new one answers again. A number is a list's only once the
list is queued to the link. The answers are held in memory and dropped with the link. `arrived`:
the look succeeded; it names the end the list gave the line, and one that names another changes
nothing. Of a change found in its base it says that change's head too (`merged`, 5.5). It is optional: a
machine service from before it leaves it out, and a data service from before it does not read it. It is taken
of an open line only, and at the next pass, if the copy here holds a change with that head
and something to show, `merges` decides whether the user is told ([README.md](README.md) 5.6). One that
does not count is dropped, and so is one of a line that a `stale` has since put in doubt; the look after the next list says it again. One that could not be looked at, its copy
not read or the record not written, stays for a later pass: at the latest five minutes after the one, five seconds after the
other, as for a list. All of them go when another list is given. A success is no longer shown once the line has another end. `failed`: with a typed reason, git's own words in it cleaned again here to
one line of 200 characters with no path and no hidden or direction-changing character; a version
is digits and dots, and the one required is the data service's own. `stale`: the mirror does not
hold what the list said, and the list is sent again. **Of this one alone an earlier list's
number counts too**: the present list can have been read before the push landed. It has the list
made again and writes nothing else. A list being made when a `stale` comes is thrown away, and
until the next is queued no `arrived` is taken for that line: a branch that went back to the old
commit would look copied. One with the present number also undoes the line's `arrived`.
`no_mirror`, with the repository's format: a mirror is made if there is none, one at a time, and
the list is sent again to each machine that has the repository in its list; one of another
format is reported and never replaced. **Whether the machine may ask for it is decided after the
mirror was looked for**: the same link is bound, the machine is not removed, and a line of that
list is still to be copied. A mirror made anew forgets which ended lines were done. When it
cannot be made (its place is away), the reason is recorded and no list is sent: the next look
asks again. It differs from an order in one thing: what it asks can be done again without harm
(pushing a commit the mirror has changes nothing), so it needs no row of the machine's record
and no "once per id".

**A look** is one `git for-each-ref` in a repository's place, which gives every listed
branch's commit at once, and the resolving of each line's base (5.3). A line whose pair (its
two commits, and the branch and base they were found by) is not what the mirror holds for it is
pushed, and only such a line. What the mirror holds is what the newest list said, then what each
push of the machine's own put there; nothing of it is stored. **The data service sends the list
again after it makes a mirror** (5.1, 5.8), and that list says of every line that the mirror holds
nothing: so a mirror made anew, or a place that came back as another disk, is filled for lines
with no new commit too. With the link up and no new commit, nothing is pushed and so nothing
fails: **what then finds a mirror that went away is the read of the code**, which makes it and has
the list sent again; it does so only for a mirror a list said was there, for one that never was
is no loss. That read itself answers "no code has arrived yet", and the next one has the
code.

**When a look is made.** Decision 87: an event wherever one can come, and a deadline
only where none ever can. Both hold here.

| What asks for a look | Why |
|---|---|
| **A turn of an agent on that machine ended**: its `turn_ended` notice, which passes through the machine service as it happens (sidecar.md 3.3) | Commits are made inside turns |
| **The list arrived** (an opening, a line added or changed) | What was missed while cut off, and a new line |
| **Five minutes after a listed repository's last look** **[two-way]** | The deadline, for what gives no event: a commit made by hand in a terminal there; a tool call that runs long and commits several times before its turn ends; a process an agent left running that commits. Any look of the repository sets it again, so a repository whose agents end turns is not looked at by the clock at all |

Turned down:

| | |
|---|---|
| A hook in the working repository | The user turned it down: no hook, the repository unchanged. An agent can also remove it |
| The end of a tool call (`tool` `completed`) | It is a row of the output, read by the reader that sends output, and output takes turns with commands with no bound on how far behind it is (services.md 8.1): after a reconnect a commit would wait behind a day's backlog |
| Watching the repository's directory | Git keeps refs in three forms (loose files, `packed-refs`, reftable) and worktrees share them, so the watch is of the whole git directory, which changes at every step of an agent's work; plus a watch per directory on Linux |
| A timer alone, every few seconds | Main's way. The event is there for the common case |

- One look runs at a time per repository; a request that comes during a look leaves one
  more to make, however many came.
- **What a look costs, measured** (section 11 item 4): 100 to 220 ms, in five git
  processes, in a repository of 3,500 branches, 30 worktrees and a pack of 1 GiB; not
  the few milliseconds this design supposed. So the deadline is five minutes and not
  one: a look a minute for each listed repository would be paid all day for the rare
  commit that gives no event. The look at a turn's end stays as it is. It is one per
  repository whatever the number of agents (the rule above), and looks of different
  repositories share the machine's git slots: twenty at once, with two slots, were all
  done in 1.66 s.
- **What the page can promise from it**: an agent's commit is in the mirror when its
  turn has ended, a look and a push later (the push's time between two machines is item
  3); a commit that gave no event is there within five minutes. No "at once", and no
  time in the page's words (5.6).
- A cut-off machine looks at nothing (it could push nothing); the opening's list brings
  the look that catches up.
- **A line whose push failed is not pushed again before a pause**: 5 seconds, doubled at each
  failure in a row up to five minutes, whatever the line's commits are then; a success ends it, a
  list or a new link does not. Without it a mirror that refuses at once would go round for ever:
  `stale`, a list, a look, a push. The machine looks again by itself when a pause is over.
- **A failure that is not one line's own** (the mirror away or not answering, git ended by its
  limit) pauses the repository in the same way: the look goes on to no other push, its slot is
  free for another repository, and after the pause the line that has waited longest is tried first.
  A failure only one line meets does not make the others' pause longer. The line's own are: its
  ref locked or refused by git, a broken ref, objects a partial clone lacks.
- **After `stale`, a push whose end git did not say, or a mirror that is gone**, nothing is pushed
  for the line until the next list. So also when a list came while its push ran: what that list
  says was read before the push or after it, and no one can tell. The line is `stale`, and the next
  list says what is there. A push's end says nothing of another mirror than the one it went to.
- **A look is good for as long as the newest list of its link says the same** of the repository
  (its place, its mirror, the mirror's format) and of the line (its branch and base, which end it
  has). An answer has the number of the list by which it was compared with what the mirror holds,
  the newest at that moment. A list asks for a look of every repository all the
  same, so that each line is answered for it; a repository that waits keeps its turn whatever
  lists come.
- **An ended line is over once a look after its end arrived**, in the machine too: its branch's
  name may go on to other work, so it is looked at no more. A later list of the same link that
  still has the line (after a `stale`, or with the mirror made anew) is answered by what that look
  found, compared with what the list says is held and pushed if they differ. **That holds for one
  end on one link**: when the list names another end, or over a new link, its branch is looked at
  again.
- **A link that was cut, or a machine that was removed, begins no push.** One that runs may end
  (5.4). The pauses stay.
- **What a list may name.** A list that is not as the data service writes one (its size, a number
  that is not a later one of its link, an id that is not one or is there twice) changes nothing,
  and the one before stays. The mirrors are pushed to only in the directory this machine's own
  `workriver.json` gives, read again at every link: the list's path must be in it, and the path git
  gets is made here of that directory and the repository's id. While the file cannot be read
  nothing is copied on that link, and the reason is told for each line. **A machine that joined over
  ssh** has no such directory: it pushes to the path of the list, which must be absolute and end in
  the repository's id. Git quotes it for the shell over there; one that begins with `/~`, or holds
  a quote, `\`, `!` or a control character, is refused, and the reason told for each line. A clone of workriver's own (`repos/`) is used
  only while its directories and its `.git` are directories and no links. **That a local path is one
  the user registered is checked by the data service alone**: the machine keeps no list of them.

### 5.3 The push

```text
GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 \
GIT_ALTERNATE_OBJECT_DIRECTORIES=<the place's object directory> \
git --git-dir=<data>/pushes/<repository id>.git push --porcelain --no-verify \
    --force-with-lease=refs/workriver/lines/<line id>:<what the mirror holds, or nothing> \
    --receive-pack=<git's, reading no account's configuration> -- <mirror> \
    <pair commit>:refs/workriver/lines/<line id>
```

- **One ref a line, at a commit that names both ends** (a pair): the head and where it meets its
  base, as its parents and in its text with the branch and base. A reader gets the two from one
  lookup. **The lease, and no `--force`**: a push made from an older state is refused and is
  `stale`; it never undoes the newer.
- **`<data>/pushes/` is this service's alone**: private to the account and no link. A directory in
  it is kept between pushes. One that is not as a push needs it (its settings, its format, the cut
  of a shallow clone that has moved) is left as it is, and the next name is used:
  `<repository id>.git`, `.git.1`, `.git.2`.
  The repository that is copied is never the one it is pushed from, whatever its name.
- **A repository that was removed and cloned anew** may not have the head of the pair the mirror holds.
  Git reads that head before a push, to tell whether the push only goes forward, and ends where it
  cannot. So each push first asks whether the head is there. Where it is not, the new pair stands in
  for the expected one (`git replace`) in `<data>/pushes/`, under
  `refs/workriver-replacements/<the expected pair>/`. That push alone reads what stands in, and only
  there: a repository put back later makes two pairs stand in for each other, and git ends where it
  reads both. These refs are kept. The lease is the same, and so is what is sent. With the head there
  the push is as above.
- **workriver takes nothing away**, not here and not among the mirrors. A directory is made under a
  name nothing has, `.unfinished-<its name>.<a number>`, and renamed when it is whole. **A crash, or
  a making that fails, leaves it there**, beside where it was to be: in the mirrors' directory (one
  at a time is made) or in `<data>/pushes/` (two at a time). **At most three of one name are left**:
  one crash stops nothing, and with three there a try makes no fourth and fails, with a reason that
  names them, the pauses of any failure, and their directory in the service's log (a reason never shows a
  path). **What a person does then**: put right why they could not be finished (a full disk, a git
  that is too old), and remove the `.unfinished-` directories there; the next try goes on by itself.
  One can be only partly made; it has some kilobytes, or some megabytes for a shallow clone with very
  many cuts. workriver itself removes none.
- **Each git of a look has 30 s. A push has five minutes, and an hour while the mirror holds
  nothing of the repository** **[two-way]**: a line's new commits took 0.1 to 0.3 s and a first copy
  of 22 MB 2.4 s, so an hour is some 30 GB; a push that is ended begins again from nothing.

- **The base rule: the place is never the git directory of a git that touches content or
  pushes.** A repository's config, attributes and hooks are written by agents, and git
  starts the programs they name (a filter, a diff driver, a `url.<x>.insteadOf` that rewrites the
  mirror's address into an `ext::` command where `protocol.ext.allow` lets it,
  `core.sshCommand`, `credential.helper`, `push.gpgSign` with `gpg.program`; `--no-verify`
  covers the hook only). So the push runs from a git directory of workriver's own, with
  its own config only (no global or system config), and the place's objects as an
  alternate; the place's config is never parsed for it. What still runs in the place is
  the look at its refs and `HEAD` (the two commits resolved, and where they meet), under the fixed words every git of `workriver-scan` has
  (`--no-lazy-fetch`, `core.fsmonitor=false`, `log.showSignature=false`,
  `GIT_TERMINAL_PROMPT=0`), and the code view reads committed objects with plumbing only
  (`diff-tree -p` with no external diff, no textconv and the commit's own attributes,
  `rev-list`, `cat-file`). Run by
  the security review of the repository-config fix: the push and `diff-tree -p` from an
  own git directory with the place's objects as alternate worked with the place's config
  broken; `git -C <place> push` with `url."ext::<program> %S ".insteadOf = <the mirrors'
  folder>/` and `protocol.ext.allow = always` in the place's config started the program. **Still open (deferred to L5):** reading the place's config
  can block (an `include.path` naming a FIFO nobody writes), and no git of a read has a
  time bound.
- **Commits, not names, on the left**, resolved first. `head`: `git rev-parse --verify
  --end-of-options refs/heads/<branch>^{commit}`.
- **`base` is resolved on the machine** (`workriver-scan`'s `mirror::look`; page.md 14.1,
  A5a): where the branch meets the line's base or
  that base's upstream, whichever it forked from. A bare mirror has no upstream to ask, so this step
  cannot be made there; pushing the line's local base as it stands would count the
  commits a stale local base lacks as the line's again, which A5a fixed.
- **A branch that does not exist** (a line is recorded before its branch is made, or it is gone)
  is not a failed push: nothing is pushed, the look succeeded and is answered `arrived`, which
  also ends an ended line; the page says "no code has arrived yet" (5.6).
- A branch or a base is an agent's text: it is never given to a shell, never placed where
  git reads an option, and never becomes a name over there.
- `<mirror>` is the path the list gave; from a machine that joined over ssh, that path at the
  user's name for the always-on machine (`<name>:<path>`, 3.2). **Two transports are built**, a path
  of this computer and ssh; each push allows its own alone (`protocol.allow=never` and the one).
- **Over ssh nothing but git's words says what became of a push.** On one computer a refusal is
  followed by a look at the mirror and its ref; from another there is no such read, and none is
  guessed: the push is of unknown outcome, the line waits, and the data service is asked for its list
  again, which says what the mirror holds. What git there says itself is taken: the ref is stale, or
  locked, or there is no mirror. The mirror's object format is the list's: a repository of another is
  not pushed, and the line told so.
- **Its reason over ssh is the line before git's last words**, which are always the same ("Could not
  read from remote repository", "the remote end hung up unexpectedly"): that line is ssh's own
  ("Permission denied (publickey).", "Host key verification failed.") or the last one from over there
  (no `git-receive-pack`, a login shell that prints). The first line is not it: a banner or a notice
  can stand before. Cut and cleaned as every reason.
- `--no-verify`, no remote, no upstream: as decided. The working repository gains nothing
  and loses nothing.
- **What comes of it is an observation** (S3), sent up the WebSocket and written nowhere: the
  answers of 5.2. Git's own words in a reason are another machine's text: cut to a fixed length
  and shown as text. **An observation of a line that is not in the list given to that machine
  changes nothing.** `arrived` does not say what was copied: it says only that the mirror moved (C1), and of a
  change found in its base that change's head (`merged`, 5.5); the read takes the ref. **The machine says it of each push that arrived**, and else once for each
  list: a look that found no branch yet said it too, so the first code of the line would go by
  unsaid. **A clone that is not made yet is as a branch that is not**: a line is recorded before
  its agent clones. A clone whose code was copied before and is away, and a path the user
  registered that is not there, are failures. A failure is said once for each list until its
  reason is another. The data service keeps the latest per line in memory, for the bound
  connection, and tells the page that code changed (a notice of the kind `code`) at each `arrived` and at each
  failure that is another than the last, which it also logs, with the machine, the repository, the
  line and the reason. So it does for a mirror it could not make, or not read for a list: tried
  again and failing alike, neither is told a second time. After a
  restart of either service the opening's look states it again.

### 5.4 By which connection

**Git's own, as git makes it: `git push` over the user's ssh, a connection per push.**
That is the way with no mechanism of ours, and the default until measured. The push's
ssh is given the options of 3.2's table (through `GIT_SSH_COMMAND`; they are written once), so a
connection that died without closing ends the push after 30 s. A push
therefore cannot hang and hold the one look of its repository. **The end of the link
does not end a push**: the push has its own connection and its own probe, and a first
push of a large repository that is healthy is not thrown away because the link went.

What a push's ssh has otherwise than the link's: no `-N` and no `-L`, and

| Fixed for a push | What the user's own would do |
|---|---|
| `ClearAllForwardings=yes` | Take the ports of their forwards once more, for as long as the push runs |
| `RemoteCommand=none`; `SessionType=default` | Run another command than git's, or none |
| `RequestTTY=no`; `StdinNull=no` | Change or close what git sends |

**It ends with the service and with the machine's removal**, as the link's ssh does: git and what
it starts are one process group, and a small shell in it holds the reading end of a pipe of the
service's. When that closes, however the service ended, the group is asked to end and killed 2 s
later. What was not pushed is found again by the next look.

Sharing the link's ssh connection with the push (`ControlMaster`) is added only if
section 11 finds that a connection per push costs too much (item 3) or that each new
connection asks the user to authenticate (item 1). It would bring two things to say
then: a large push on the shared connection can delay the heartbeat (item 2), and a
shared connection lets new sessions open on the always-on machine after the 20 hours
ended, for as long as it lives.

This is not a second way for the two services to meet (S9): no record crosses by it. It
is git reaching a repository, as it reaches the project's remote.

### 5.5 What does and does not cross

| | |
|---|---|
| **Work not committed** | **(decided 2026-12-12, Q1): (a), the page's code view shows committed code only; uncommitted work on the page is put aside until after next is on main.** Both ways stay written here as they were asked; (b) is not built. Today's workriver (main) shows changes an agent has not committed. The new page, as N4 built it, reads the branch's commit and shows commits only. **(a) Commits only**: with the mirror it stays so, on one computer and on several, and the user sees an agent's work when it commits. **(b) The work tree too**: at each look the machine service also makes one commit object of the work tree's state (through an index of its own: no ref in the working repository, nothing checked out, the branch untouched) and pushes it as a third ref of the line, `…/work`; the page shows it beside the commits. Its cost: objects written into the working repository at every look in which the tree changed, a third ref a line, and a look that costs a pass over the work tree |
| **A branch rewritten** (amend, rebase, reset) | The ref is moved to where the branch is, by the lease of 5.3 and not by `--force`: the mirror says what is so, and nothing builds on it. The commits of before must stay readable, so that a commit a record names (a review's `reviewed_sha`, a piece of evidence, a merge request's candidate) can be read: the ref's log, kept for ever (5.1), keeps its objects. **The read itself is not built in N5**: the one read of a commit, `?commit=`, refuses a commit outside the line's `from..to` (`diff.not_in_line`, as built), so after an amend the page says of a reviewed commit that it is not one of the line's. The settings are kept all the same: they cost nothing and must be there from the mirror's making. A read of such a commit needs a rule of its own for "of the line" beyond the range (one mirror holds every intent's lines: R17's scope) and a test in L5; it is not designed here |
| **A branch merged into its base** | Where the branch is now has nothing to show against its base. **The mirror keeps the last pair that had**, when its head is in the history of the branch's head now, whatever was committed or taken in from the base since: the page goes on showing the change it showed. **The machine says so**: its `arrived` then names the head of that change (`merged`), and what it means for the user's yes is the data service's to decide ([README.md](README.md) 5.6). Git is asked nothing more for it, and nothing is fetched. A squash or a rebase leaves other commits in the base and is not seen. A branch moved back to its base does not have that head in its history, and its pair is replaced. Commits made after the last look and merged before the next are not in the mirror's pair |
| **A commit that never reached the mirror** (made and rewritten between two looks) | The page says of it what it says of any commit it cannot read: "not here" |
| **A merge's resulting commit** | It is on the trunk. It is in the mirror only when a line's branch holds it. The page shows its hash from the record (`merge_result.merged_sha`); page.md has no read of its code |
| **A large repository** | The first push of a repository sends its whole history, once for all its lines and machines; a later push sends what is new. Until the first one ends the page says that no code has arrived yet (5.6). **A push that is cut starts from nothing**: git discards what came. **A stated limit**: on a link that is cut more often than the first push takes (a laptop that sleeps, the 20 hours, a slow uplink), the first push never ends. Section 11 item 3 measures the first push against the link's ordinary life; nothing is built for it unless that fails |
| **A clone that lacks objects** (shallow, partial) | Git refuses or fetches as git does; a refusal is the line's `why`. A shallow clone's commits arrive with the place its history is cut at. The commit there reads to git as one with no parent, so it is not listed among the line's and is not shown by itself (`diff.at_the_cut`); the line's whole change is as a full clone's |
| **Files kept outside git** (LFS) | Their pointers cross, as text, and the page shows the pointer. Their content does not. Told to the user (section 14) |
| **A closed or dropped line** | Leaves the list; its refs stay, so its code is still read. Every push is answered with all refs of the mirror: what that costs after a year is item 3 |
| **Between working machines** | Not the mirror's: through the project's remote, as today (door 30) |

### 5.6 What the page shows **(decided 2026-12-12, Q5; the words confirmed by the user 2026-12-29)**

**One quiet line over a line's code, and nothing while all is well.** It has a room of its own
under the pickers, always there, so that it comes and goes and moves nothing. The first of these
that holds is the one said (`code/hint.ts`, from the facts of `GET /api/lines/{id}/code`):

| When | Over code that is there | Where none has arrived |
|---|---|---|
| The copy has another pair of commits than the one read | "Newer code has arrived.", beside "read again" | (it is read by itself, page.md 5.2) |
| The line's machine is cut off | "desk-mini cut off since 14:02 · this may not be the newest code" | "desk-mini cut off since 14:02 · no code has arrived yet" |
| Its workriver is from before it could send code | "workriver on desk-mini is too old to send code. Update it there." | the same |
| It was removed | "desk-mini was removed · this may not be the newest code" | "No code of this line arrived." |
| The last push could not be done | "Newer code has not arrived: " and the reason | "The code has not arrived: " and the reason |
| The line's branch or base was changed since | "This line’s branch or base was changed. This is the code from before the change." | |
| The copy cannot be read | "The copy of this line’s code could not be read." | the same, as the read's refusal |
| Nothing is there yet (the first copy is under way, or the branch is not made yet) | (a copy lost since is brought again by itself, and not said) | "No code has arrived yet."; of an ended line "No code of this line arrived." |

**A line left behind (5.2) names no machine**: nothing more of it comes from the one its intent
is on now, which may never have had it. Over its code there is no line; where none arrived, "No
code of this line arrived." Opened again, it is said as any other.

**Where no code has arrived the sentence stands in the code's place**, once, and not on the line
too. "This may not be the newest code" and not "the code as it last arrived": newer code may have
come just before the cut while the reader still has the older before them.

**The reasons with words of their own**: the base was not found on that machine; its repository
is a partial clone and lacks files; its git did not finish in time; the folder for the copies is
not there; its repository uses another git format than the copy; git refused the copy, in git's
words; git failed there, in git's words; it has no git, or one too old, each with the version
needed. Every other reason, and one this page does not know, has one sentence that sends the
user to workriver's log, which has it (5.3). **A reason names the machine it is so on**: what the
line's machine reported is of that one; what failed at the data service itself, before or after
the push, is of the always-on one, so that nobody mends git on the machine that has it. How long
the first copy takes is measured on one computer only (item 3); the words promise no time.

From section 7.1: a machine that was made and has never connected says **"not connected yet"**
on its card and wherever its connection is shown; the code view says of its lines that no code
has arrived yet.

### 5.7 Cleaning

**Nothing is removed in this version (decided 2026-12-12, Q6: nothing deleted, the size shown)**, as nothing is anywhere
(services.md 8.2). The always-on machine's disk holds every repository's history once
and every rewritten commit. A push has no bound on its size, and the mirrors share the
disk with the database unless the line of 5.8 names another place (section 8, a full disk). The machine's card shows the mirrors'
size beside the output files' (page.md 6.2) **(decided 2026-12-12, Q6)**.

**The size is measured when the user's card of the always-on machine is read, and by nothing
else**: when it opens, when its connection comes or goes, and by "read again". No timer, no
push and no list of the machines measures it, and it is not kept. The data service walks the
mirrors' directory, the one 5.8 names when there is one, on a thread of its own, one walk at a
time, and follows no link in it. What it says is what the files take on the disk, as `du`
counts it, of every `<repository id>.git` there, those of repositories that were removed too;
what else the user keeps in that directory is not counted. The card waits 2 s
for it **[two-way]**: past that it says "not measured in time", never 0, and the walk goes on
for up to 30 s, so that reading again finds the disk's directory in memory. Measured on an Apple
laptop with a year of made-up data (12 mirrors of 6,700 loose objects, the most git leaves
before it packs them, and 3,500 lines: 91,000 files, 359 MB): 0.19 s on its own disk, 0.6 s on
a disk image, and 1.7 to 2.0 s for the first walk after that image was attached.

Under it, **each machine's card says which git its service runs**: its version, "Git not found",
or that it is too old and which version is needed. Too old is what that git says itself of the
option every read has, not its number: an option can be brought back to an older one.

### 5.8 The place of the copies **(decided 2026-12-12; the form is proposed)**

The user keeps the copies of the code on another disk than the database's, an external
one. **One line of the data service's configuration names the directory the mirrors are
in** (`mirrors = <path>` **[two-way]**). The database, the output file, the attachments
and everything else stay in the data directory.

**The one rule: the place is a directory the user made, and workriver never makes it. A
place that is not there is "the code cannot be read or written now", for what the last row
of this table names and for nothing else.**

| | |
|---|---|
| Who reads the line | **The data service**, which owns the copies: at its start, with the rest of its configuration. A machine service learns a mirror's path from the list (5.2), and a changed line reaches it with the list of the next start. **It reads the line too, in the `workriver.json` of its own data directory**, to check that the list's path is in that place (5.3). The one beside the data service shares its data directory, and so the file; one on that computer with another data directory has to have the line written in its own file, or it copies nothing and says that the folder is not there. A machine that joined over ssh has no such line. It is `"mirrors"` in `workriver.json`, an absolute path. Without it the place is `mirror/` in the data directory. The data service makes it when it is first used and checks it before each use: a link, another account's directory, or one that others may enter is not used, nothing in it is listed, read or made, and the service goes on. A place the line names is the user's own: it may be a link, and it is not checked |
| What the data service makes | Only `<repository id>.git` inside the place, never the place or a directory above it. A disk that is not attached is then a directory that is not there, and nothing is written where the disk would be. **A stated limit**: a place that is a mount point itself still exists, empty, when its disk is away on Linux, and mirrors would be made on the disk under it. The line names a folder on the disk, not the disk; said where the line is documented |
| The data service's start | **Does not look at the place.** A place that is not there stops nothing and is no error of the start |
| A push to a place that is not there | Git's own failure, by the path or over ssh alike (the repository is not found): the line's `{line, why}` with git's last line (5.3). Nothing of workriver's answers in git's stead |
| What the page shows | The line of 5.6, **"newer code has not arrived: " and the reason**, the folder for the copies being away. A read of the code from a place that is not there is refused, "the copy of this line's code could not be read", and the line over it says the push's reason. **No line is added for it** (the user: the existing line covers a place that is not there) |
| When the place is back | Nothing announces it and nothing watches for it. Mirrors that are in it are read at the next read. A line's next look (a turn's end, or the five minutes of 5.2) pushes again, since a failed push is not a push. A mirror that is not in the place (never made, or the place came back as another disk) is made when a failed push to it is reported **or when the code is next read**; the data service then sends the list again (5.2), and its arrival pushes every listed line |
| What depends on the place | **The mirrors, and so the code view, the mirrors' size on the machine's card, and the one message of a merge without the user's yes, which waits until the copy can be read ([README.md](README.md) 5.6). Nothing else**: no start, no order, no delivery, no record, no other read. A rule that would make anything else wait for it is refused in review |

Turned down: a check of the place at the start (it would stop workriver for a disk that
is unplugged); a watch of the disk (an event of the system's, per platform, for what the
next look finds anyway).

## 6. A message's files

**(decided 2026-12-10)** in its direction; what is built of it was decided 2026-12-28.

**An agent asks for a file and gets the path of its own copy.** Two commands print a text, then
ask the agent's machine service for each of its files:

| Command | Asks | Whose right |
|---|---|---|
| `workriver output show ID` | `GET /api/outputs/{id}/files/{n}`: the output and the file's place there, from 1 | R27: who may read that output |
| `workriver chat show MESSAGE` | `GET /api/attachments/{id}`: the file's id, which the message's read gives | R16: who may read the message; a blind worker, its own thread's |

Whoever sent the message, the user, another agent or a gate's answer, it is the same. The prompt says
how many files a message has and names the command, and so do `chat read` and the brief beside such
a message ([agents-cli.md](agents-cli.md) 5.2). One path on one computer and on several:

- The machine service finds the agent by its token and asks the data service with that token, as
  for any read (3.3); a sidecar's token reads nothing. The data service checks the right each time
  and answers with the bytes, the type, the size and, as the `ETag`, the SHA-256. An output that is
  not there or that a blind worker was not given, a place with no file and an id of no file are "missing".
- The copy is `<data>/agents/<agent id>/files/<sha256>.<extension>` **[two-way]**: per agent, so
  one agent's fetch gives another nothing. The directory is 700 and the file 600, each part
  of the way a directory of this account and never a link. The ending comes from the machine's
  own short table of types: another text is `.txt`, anything else `.bin`. **The name a person gave
  the file is never part of a path**; the command prints it beside the path.
- A copy that is here is looked for only after that check. It is used when it is a regular file
  of that mode, size and hash with no second name; anything else at its name is replaced. The
  original at the data service is never handed to an agent, on the same computer either.
- Otherwise the answer is written under a temporary name as it comes, its hash taken on the way,
  and renamed once its size and hash are right. A copy that is here is checked part by part too:
  the machine service never holds a whole file. An answer cut short, another hash or a full disk
  leaves no path.
- An agent's listener answers with the path, never the bytes. The command prints the text first,
  then each copy in the files' order as it comes, opened once, then what failed and why, and ends
  with a failure's exit. The same command again is the retry.
- **A limit**: that no link stands in the way is checked when the file is fetched. It guards
  against a slip, not against a program of the same system user that puts one there after the check.

**Nothing of a message's delivery changes for its files.** It is given in its place as any
message, and a machine cut off gets it when it is back; the files are fetched when the agent asks.

**Not done (the user, 2026-12-28, «按推荐»: the first step alone)**: the paths in the prompt itself,
fetched by the sidecar before it begins the message, with the messages after it waiting until its
files are here. Under that a disk that stays full would keep every later message from the agent. What
the first step costs: the agent has to run the command, and "took effect" says that the message
arrived, not that its files were opened. The files of checks, findings and notes have no command
either.

**Nothing cleans the copies in this version** (decided 2026-12-12, Q6).

## 7. Across a cut

Events, reads and deliveries across a cut are settled: services.md 5, 6.3, 7 and 8, and
delivery.md section 8, whose guarantees need nothing from this file. Three points were
not said.

### 7.1 The record of a machine's connection

`machine.heard_at` (data.md 6.1) records the transition, including during a pause:

| When | `heard_at` |
|---|---|
| **A machine is made** (`machine add`) | **The time of making.** It has never been heard; with the row's other fact, that no table is recorded for it (3.3), the page says "not connected yet" |
| A connection is bound | Emptied, including on a reconnect of the same start |
| The bound connection ends | The data service's time then |
| The data service starts | Every active row with no recorded cut time gets the time of the start. The previous service may have ended while the machine was bound or missed recording the cut |

R3 and the manager's brief each take one snapshot of the data service's
bound machines. Membership alone gives `connected`. The page uses
`heard_at` only for the time of registration or of a cut. No heartbeat
writes it. Opening and closing use the same order. A replaced connection
cannot record a cut for the new one. Finishing a restart deferred during a
pause never changes the connection time.

A connection that ends, even by cancellation or panic, releases its own
binding. After the exchange returns, the service tries to write the cut time if it released that binding.
If that write fails, the service logs the error. A change of binding tells
the page to read again (kind `projects`). All machines remain readable.
Without a recorded cut time a previously connected machine now off the
link shows "not connected" without a time.

At delegation both the picker and W12 require a live connection (the user's
decision of 2026-12-22) and the final teamlead harness registered on the
machine. Neither probes the executable. A later cut leaves the work assigned
there. The one consumer visits connected machines and uses the intent's
machine for its teamlead and workers. Each machine makes its own default
directories, including for a worker without an explicit directory. The opening
reports its data directory for the teamlead's brief and the command that upgrades
the machine (3.3). The data service does not open that path. T2 checks a local
repository against the intent's machine.

**"Needs you" is a read, not a remembered event**: an active machine that has been
connected, is so no more, was last heard 2 minutes ago or longer, and has an agent not
closed or a start that waits for it, however it came to be unbound (page.md 7.2 says what
is counted). One timer tells the page when the 2 minutes are over: it waits for the nearest
such moment of any machine cut off, and looks again after a change of a machine (a cut, a
connection, a removal) and at the data service's start. At the moment it sends the notice of
a change of kind `projects`, and the page reads again; it stores nothing and no delivery
hears of it. It does not ask whether work waits: a machine with none costs one more read, and
work that begins or ends to wait after the moment sends its own notice. It runs while work is
paused (7.3).

The development build holds the clock of this notice where a test puts it (`<data>/clock`,
milliseconds, taken and removed by the service), so no test waits the 2 minutes. It is the
clock of when a machine was last heard and of this timer and read, and of nothing else: what
issues, renews or checks a session or a proof never reads it, and the product has none of it
(`tests/product.sh`).

Everything the page shows from it is listed in page.md (the footer's words, the intent's
row, the middle's title, the machine's card, the line under an agent, the row under
"needs you", the words beside a delivery, the reads a machine answers).

### 7.2 Clocks

**No time of one computer is compared with a time of another, and none orders anything**
(door 7). What crosses:

| | Whose clock | Used for |
|---|---|---|
| A launch's deadline | The machine's; only a duration travels (services.md 6.2) | The data service's timer to ask again |
| A card's limit | The sidecar's (sidecar.md 5.5) | Its own timer |
| An output row's `at` | The sidecar's | Shown as it is |
| `heard_at`, a delivery's times, a message's time | The data service's | Shown |

A consequence, not handled, and told to the user (section 14): an output row's time and
a message's time beside it on the page can disagree by the difference of the two clocks.

### 7.3 A record that went back in time (C2)

**No backup and no restore are in this version (U19), and this adds none.** A disk
image restored, or a data directory copied back, can happen all the same. This
section lists the discrepancies the service can report. Direct edits to stored data are
outside the scope of design, implementation and testing (the user, 2026-12-16).
Report a detected error. Keep the pause below on proof of older data and the
stop for that machine's commands on a mismatch (3.3).

**A machine's files went back.**

| What went back | What happens |
|---|---|
| A command arrives out of order or with a different mark at the position | The check at M6 in 3.3 applies. It cannot diagnose a rollback at opening |
| A sidecar's head is below the notice position for that same file and start | The binding is refused at `hello` and the reason appears beside the agent (sidecar.md 3.5). This checks notices. M7 never stops a later start because a previous start lost its tail. Restarting on the same machine can reuse the same file. |

**The data service's files went back (decided 2026-12-12).** L1 checks starts
and entries. On the first of the proofs below the data service stops
taking the writes of work (the list below), and says so. No number is stored for it: the proofs are
numbers that are there today, each compared in its place.

| The proof | Where it is compared | Before this rule |
|---|---|---|
| A start a machine says it acted on, of an agent the database does not have or with a start number above that agent's row | M1 and a launch report M8 (services.md 4.1, 6.2) | The old outcome answered: that agent could not be started, without a word |
| A bound sidecar actually states a valid `entry` for a delivery the database lacks | The sidecar's frames, passed on (delivery.md R6) | "A fault of the build, which ends the connection": that agent's connection ended at every such statement |

| | |
|---|---|
| What stops | **The writes of work, as a list**: what a machine passes on (permissions.md M6, a command; M8, a report), an agent's command, and the user's acts of permissions.md sections 3 to 5 but W7a. Each is refused with the one reason. An agent's command is kept on its machine as when the data service cannot be reached (services.md 7). The background also stops claiming starts, recovering agents and closing them. No work is given, even a second time. A turn that runs goes on |
| What stays | **Every read**, and the writes the service needs to be reached and read at all: sign-in and sign-out (a session is a row), `workriver account password` (A1), `heard_at`, the bindings of machines and sidecars, the records needed for an opening (M1) and the reports of a bound sidecar (permissions.md S2 to S8, including results and a close that happened), and that a sidecar was refused for its protocol, with the side to update (sidecar.md 3.2). So a user whose session ran out can sign in and read the line, and the machine that gave the proof shows as connected |
| What the page says | One line on every view while connected. A different build takes precedence, then a lost connection (page.md 11). On the first event after reconnection the page reads again and shows the pause if it still holds. **"This data is older than what machines have applied"**, and inside the same sentence which proof it was: "… : desk-mini started an agent this data does not have"; "… : an agent on desk-mini holds a message this data does not have". The same line ends (2026-12-14, user: «加»): "Work assignments are paused, but you can still read everything." The words are told to the user (section 14) |
| How long | It is held in memory, per machine that gave a proof. A disconnect leaves it in place. After a restart the report has to come again. Removing a machine clears its proofs only. Writes are taken again when no proof stands |
| Of the writes that stop, the one still taken | The user's removal of a machine that gave a proof (W7a): it is the way out (b). The writes of "What stays" above go on as they are; everything else in "What stops" is refused |
| A fault of the build that looks the same | A sidecar that names a delivery nobody made stops everything too. That is a stop for a fault, loud and at once, as the rules ask |

**While the writes of work are paused.** The machine or sidecar that gave the proof
stays connected. The pause includes background writes of work. A first
opening still takes the command table. A changed machine start waits for the unit
that records its deaths and claims together (services.md 5.3), even across a disconnect.
When the pause ends the service handles that opening and looks again for work owed.

The manager clarified which sidecars can bind during the pause (2026-12-14).
A `hello` with a state shows the harness is up. It binds with an empty `give` and
`events {after}`, then `recorded` if the row runs by that start and no close is owed. With one
owed it begins no first message before the close comes at the lift (sidecar.md 3.4). Without a
state the service cannot tell whether the harness has started. It keeps the connection and
sends neither frame until the pause ends.
Then it sends the ordinary first batch, including a close if owed (sidecar.md 3.4).
A binding that already has its cursor gets the deliveries still owed, with no second
`events`. No launch deadline changes.

The manager kept M7 out of the pause. It copies history that already exists
and gives no work. The checks of section 3.4 still apply. The manager confirmed
on 2026-12-21 that kept commands wait while output pages continue to arrive.

KPause checks both paths with the password sign-in. The list above
also includes `heard_at` in L4 and password sign-in and account changes in C3.
An M6 order error alone never raises this pause.

**What it notices.** A start can show the database is behind when the
machine reports its numbers. A missing delivery shows it only when a sidecar states
the entry. A result that first comes after binding again can do that.

**What it still cannot notice.**

- The first batch cannot name a delivery the database forgot. Neither service searches
  the sidecar's file for it. An entry already ended, one ended while cut off, a lost
  report never made again or a sidecar that never returns can leave no proof.
- What left no number on any machine: the user's own acts on the page since the copy (a
  message not yet given to an agent, a decision, a plan, a machine added) and the
  service's own records. They are gone without a word.
- A copy so new that no machine did anything after it. Nothing of the machines' is lost
  then.
- The seconds between the start and the first opening: a write of the page then is
  taken.
- A machine that is cut off gives its proof when it opens again, not before. If it is
  the only one that is ahead, writes are taken until then.

**The cost of recovery.** These are the outcomes to explain. L3 provides
no restore procedure. On 2026-12-16 the user excluded manual changes
(«直接手动改数据不在考虑范围。有错就报错就可以了。») and proposed migration
after cutover («人手动复制不如main切换之后提供机器迁移功能，这样就不会有手动的事了»).

| Way | What the user does | What is lost |
|---|---|---|
| (a) The newer files | Needs a complete, consistent copy including every later write | Nothing if the copy is complete |
| (b) Go on with the older data (other machines, L4 and L7) | The user removes each other machine that gave proof and joins it again with a new id. The always-on machine cannot be removed. | Missing records stay missing. Removal closes agents and fails pending starts. Supersede and delegate the intents again. Unpushed work stays there (services.md 6.5). The mirrors keep the code, including refs with no line left. For the always-on machine only (a) and (c) remain |
| (c) New data | Starts with an empty data directory; registers every project and joins every machine again | Every record |

The user on 2026-12-14: «指引反正也是开agent做，写成个skill就行».
An agent the user starts by hand can read [the recovery skill](../../../skills/workriver-recover/SKILL.md).
The page shows the reason and the pause.
The skill also goes back to the version before an upgrade that changed the format of the data,
with the copy the user made then (services.md section 10). That is for one computer only: the
other machines would be ahead of the data put back, and only the ways above are left.

## 8. The failures

Each line is what the rules give. "No change" means the file named settles it.

| What happens | What follows | By |
|---|---|---|
| The link is cut in the middle of a turn | The turn goes on; its events are in the agent's file; nothing new reaches the agent. Back: a look, what is owed, the `give` with everything not ended, then ready commands and output in turn after the machine's own uplink work | services.md 5.3, 6.3; delivery.md section 8 |
| Cut while a page of output, a command or a report is on its way | The request fails or its answer is lost. It is sent again and answered as the first was: the output by its position, the command by its table, `seq`, mark and the one outcome, the report by the order's id | services.md 5, 7 |
| Cut in the middle of a push | A push has its own connection (5.4). If that was cut too: git moves a ref only after every object is there, and discards what came of a push that did not end, so the mirror's refs are as before; the next look pushes again, from nothing. If it was not, the push goes on and ends | 5.3, 5.4 |
| A push whose connection died without closing | Ended after 30 s by its ssh's own probe. The look it held is then free | 5.4 |
| **The first push of a large repository on a link cut more often than it takes** | **It never ends**, and the page says "no code has arrived yet". A stated limit | 5.5; section 11 item 3 |
| A branch rewritten while its push runs | The push carries the commits the look read; the next look sees another commit and pushes again. One look at a time per repository, so two pushes of one machine never race | 5.2 |
| A line whose branch is not made yet | Nothing is pushed; "no code has arrived yet" | 5.3 |
| A commit made by hand; a long tool call that commits; a process left running that commits | It arrives within five minutes | 5.2 |
| An agent's output far behind after a reconnect | Code does not wait for it: the look hangs on `turn_ended`, the list and the deadline | 5.2 |
| Cut in the middle of a file | The temporary file is dropped; the entry stays to do and holds the messages after it. The `give` after the reconnect has the sidecar ask again | Section 6 |
| A message with a large file, and a later one without | The later one waits behind it | Section 6 |
| The link's ssh child dies | The link is gone: the rows above, each for what was under way | 3.2 |
| A network that answers nothing (a gateway that dropped the connection) | ssh's own probe ends the child after about 40 s (39 s measured, 2026-12-28); the WebSocket's ping finds the same | 3.2 |
| The machine's computer sleeps and wakes | Nothing looks for it: the link's loop goes on, and tries again within 30 s | 3.2 |
| The data service restarts | Every machine is cut off for that long; each ssh child stays, and the WebSocket is tried again. A push that was running goes on and ends: it does not pass through the data service. Its report is lost and stated again after the opening. `heard_at` by 7.1 | services.md section 9; 3.2; 7.1 |
| The always-on machine restarts | The same, and its own agents are a machine that restarted. A push that was running fails and is made again | services.md section 9 |
| A machine service restarts | services.md 5.3. The list of lines is given again at its opening | No change |
| A machine restarts while cut off | services.md section 9 | No change |
| ssh's authentication expired on a machine | It is cut off; the page says so after 2 minutes. A push fails with it and is made again when the link is back | services.md section 9 (U24) |
| A machine made and never connected | "not connected yet", since its making. Why a join fails is in that machine's log only | 7.1; section 4 |
| A command skips a number or repeats the last number with a different mark | It gets no decision and the machine's refusal record gives the reason | 3.3 |
| **The data service's files went back in time** | On the first proof that a machine is ahead, the data service takes none of the writes 7.3 lists as stopped (sign-in, the bindings and `heard_at` go on) and the page says "this data is older than what machines have applied", with the machine and the number; reads stay. What left no number on a machine is lost without a word. Three ways out | 7.3 |
| The same machine id on two computers | While the first is connected, the second opening is refused and the first is not disturbed. The card shows both. After a cut the first to pass the opening checks wins. If a copy of the same data directory wins, the data service records the other's starts as ended and can start its workers on the copy while the original processes still run. | 3.3 |
| **Two data services on one database** | The second does not start: the lock in the place where the database is | services.md section 10 |
| **Two data services, two databases** | A machine reaches the one its configuration names. At the other its id is unknown and it is refused, "not a machine here". The always-on machine's own id is the one id both can hold (services.md section 10): its machine service then meets a table that is not its own and is refused by 3.3 | permissions.md M1; 3.3 |
| A machine and the data service of different versions | They work together through the API (U13). A sidecar's frame of another protocol number is refused at `hello` | services.md 4.1; sidecar.md 3.2 |
| A machine is removed while cut off | Nothing is given to it when it is back: its opening is answered 410 and it stops trying; its kept rows stay as they are | services.md 6.5, 7 |
| git is missing on the always-on machine (not on the data service's `PATH`) | Everything but the code view goes on. The data service says so at its start (its log) and on the always-on machine's card; a read of the code fails with that reason. Every machine's service does the same for its own git: once in its log as it starts, and on its card, which asks git each time it is read. A `git` that only fails, as Apple's does without its developer tools, is missing too | Section 4 |
| git is there, and `git-receive-pack` is not on the `PATH` of the always-on machine's ssh login | **Only pushes from other machines fail**, each with ssh's or git's own reason (`why`): "newer code has not arrived: " and it. The data service cannot see that `PATH` and reports nothing of its own; the mirrors that are there are read as before, and a push by path on the always-on machine itself is not touched. The probe's line 2 finds it beforehand | Section 4; section 11 item 1 |
| A machine cut off after delegation, before the team starts | Under "needs you" after 2 minutes | 7.1 |
| An agent's file went back in time | Its binding is refused at `hello`, with the reason beside the agent | 7.3 |
| The data service lost power | With `fullfsync`, no answered commit is lost. | 3.3; 7.3 |
| The place of the copies is not there (a disk not attached) | Everything but the code view goes on. Pushes fail with git's reason, the code view says "newer code has not arrived: " with it, and a read has no code to show. Back: read at once; pushed at the next look | 5.8 |
| The always-on machine's disk is full | A unit that cannot commit promises nothing, and the machine sends again (services.md 7). A push is refused by git: the line's `why`. Nothing more is designed | — |
| A machine's disk is full | A command that cannot be written as a row is answered as failed, not as kept. A message's file that cannot be kept is said by the command that asked for it, with the reason; the message was given | S3; section 6 |

## 9. Security at the machine boundary

**The decision stands (U9): every joined machine is an administrator of the data, and its
ssh login is not restricted.** This section says what that is, so that nobody reads more
into the checks that exist.

**What a compromised agent machine can do.** The account workriver runs under there holds
a login on the always-on machine. So, whatever this design checks:

| It can | Because |
|---|---|
| Read every record, every agent's output and every attachment, of every project | It can open the two files with that login |
| Write anything into them, as anyone | The same. Through the API alone it can already act as any agent of its own machine: a kept command's agent is the machine's word (services.md 7) |
| Become the user of the page | It can run what `workriver account password` runs. Short of that, it can write output rows and commit content that the page draws: the page's escaping of text is the boundary there, as on one computer |
| Run code on every other machine | By writing a start of an agent there, which that machine's service carries out |
| Read the code of every project that has a line anywhere | The mirrors are on that disk |
| Move any line's refs in any mirror, another machine's lines too, and put any content there and into any file an agent is given | It can write there; nothing holds "its own lines" |

And the other way: **the always-on machine can run anything on every joined machine**,
by the orders that are the product (start an agent with a prompt, end processes).

**An agent is such a compromise away from none of this**: it runs as that account. The
tokens and the permission rows are "a rule for agents that follow the rules, not a guard
against a process of the same account" (runtime.md 4.1), and this file changes nothing
of that. The machine service runs `git for-each-ref`, `rev-parse` and `push` under the
working repository's own configuration, which an agent can write (`core.sshCommand`,
`core.fsmonitor`, `url.*.insteadOf`). **For an agent with no sandbox that gains it
nothing: it runs as that account. For an agent in a sandbox it may**: the machine service
runs git outside the sandbox, so a configuration the agent can write is run or followed
there (a command of `core.sshCommand` or `core.fsmonitor`; a push sent elsewhere by
`url.*.insteadOf`), which for Codex under `workspace-write` may be a way to the network.
Nothing is built against it, by the user's decisions (the sandbox is the harness's, and
what an agent writes into workriver's or the repository's own files is the sandbox's to
stop); whether a sandboxed command can write the repository's `.git/config` is section 11
item 6's added question.

**U9's unrestricted login is now something the design stands on**: the forward of a
socket file and the push both use it. Restricting that login later is no longer free.

**Who reaches the socket files.** On a working machine and on the always-on machine: that
account and root (the directory is 700; ssh makes its socket 0600). The page's port and
a machine service's port on `127.0.0.1` stay open to every account, guarded by the
session and by tokens.

**What git runs on the always-on machine on bytes another machine sent.**

| What runs | On what | Bounded by |
|---|---|---|
| `git-receive-pack` in the mirror, started by the machine's ssh login: `index-pack` or `unpack-objects` (inflating, deltas, the hash of every object, connectivity), in a quarantine that is dropped if the push does not end; then git's own repack when it finds it due | A pack the machine sent | **No size bound**; the mirror shares the disk with the database |
| Hooks | — | None runs: the empty template and `core.hooksPath=/dev/null` (5.1) |
| The data service's reads (`merge-base`, `rev-list`, `diff-tree -p`, sizes), with `--no-ext-diff --no-textconv` as built | Commits and trees a machine pushed | Parsers only. A pushed `.gitattributes` can name no command: drivers are configuration, and a push writes none. Submodule URLs, symlinks and `.git` paths are never acted on: nothing is checked out or fetched there. Each read's size is bounded as built (`views/diff.rs`) |

**What is checked on another machine's bytes all the same**, and why: they can be of
another version, cut short, old, or a mistake of configuration. None of it is a guard
against the list above.

| The check | Against |
|---|---|
| A frame that does not decode ends its connection; a field not known is ignored (services.md section 2) | Another version; a stream cut short |
| What a machine passes on is about its own agents: the agent of a command, an output page or an observation is on that machine, or it is refused (permissions.md 7.2, "its agents") | Two machines' configuration files swapped |
| The table's identity at opening, the `seq` and mark at each command (3.3); an agent's file at its `hello`; a machine or a sidecar ahead of the database (7.3) | One id on two computers; a data directory used again under a new id; a record that went back, on either side |
| An observation of a push names a line of the list given to that machine, or changes nothing (5.3) | Two machines' configuration files in a muddle |
| A frame above 64 MiB is refused; pages and files have their bounds (3.4) | A length that is wrong |
| A fetched file's hash is compared (section 6) | A transfer that went wrong |
| Git's `why` is cut to a length and shown as text (5.3) | Another machine's text on the page |
| A branch, a base, a file's name: never an option, a shell word or part of a path, in what workriver itself passes (5.3, 6) | An agent's text, which is a boundary of its own, on one computer as well |

**What section 3.1 changes**: with a port, any account of a shared computer, and any
page open in a browser there, was inside this boundary. With a socket file, only the
account U9 names.

## 10. What of the merged code changes

Read at the tip N4 left (`adb1282`); no line was counted. **N5 is built before the
cutover (decided 2026-12-12)**, so its slices meet the cutover's own units. Where they
meet, the thing is built once, in the slice named here:

| What | Built once in | So |
|---|---|---|
| The product's entries | **L1**: `workriver serve`, `workriver machine` and the hidden `workriver host`, with nothing of the development entry or the stand-in in the product binary. No one-process product entry is ever built; the development build follows L1 as two processes | L1's acceptance adds: the product binary holds no testing symbol |
| The old Rust system (`server/`, `cli/`, `runtime/`, `common/`, the old `main.rs`, `workriver-core`, `workriver-data`) | Removed by its own unit **before L1**, which frees `main.rs` and `cli/` | `runtime/ssh.rs` is read for section 3.2 from `main`'s history, not from the tree |
| The retries that back off, a delivery that carries its agent, and every change of a frame's shape | Their own unit **before L1**: it changes `agents/consumer.rs`, the daemon's loop and the protocol, which L1 moves and feeds from another process | L1 moves code that holds; after L1 these frames are under `/api/v1/` |
| Ending the sidecars of before | **L1**: a machine service ends them at its start, before it opens its WebSocket (services.md 5.3) | L1's acceptance adds: the service killed with three agents running leaves no sidecar of before |
| A harness named by its path | Not a setting: no configuration file names a harness. In **L1** the user adds one on the machine's page ("add harness", confirmed by the user; the user's design of 2026-12-13, [runtime.md](runtime.md) section 9). The machine runs that path as its account to read the version. Only the user may ask. Confirmation checks again before writing | — |
| Sign-in by password and `workriver account password` | **C3**: the command asks through the socket file L1 makes (3.1) | L1 makes the socket file and nothing of sign-in |
| An agent's command | **L3 builds the transport**: `cli/client.rs` to this machine's service, the command table, "kept", `workriver kept`, the exit status of a kept command. The command tree, the guides and the guide handed to a start, **with the sentence of 3.5**, are the command line's own unit, which merges **after L3** and takes L3's outcomes as given (recorded, refused, kept as number N) | L3's acceptance with a real model (3.5) is run at that unit's merge: it needs the real command line |
| The machine in `work`'s reads | **L4**, in the same merge that writes an agent's machine from its intent's; before it the one process would start another machine's team on itself | — |
| The code view's read | **L5 only**; nothing of the read is touched before | — |
| The configuration file and this machine's own row | **L1**, by the plan confirmed by the user on 2026-12-14 (services.md 10). **L7** adds the join over ssh: `workriver init --ssh --join`. The settings for two directories wait until after the cutover (the user, 2026-12-28). There is one writer of the file. | Either service can start first. Only the data service makes the local row |

| Where | Change | Slice |
|---|---|---|
| `settings.rs` | Both services read the same four settings. The data service registers its machine through `projects/` | L1 |
| `node.rs`, `main.rs` | One process is the data service and its machine's service together (services.md 11.3, under step 4). It becomes two entries, `serve` and `machine`. `serve` holds no sidecar and no child | L1 |
| `agents/runtime.rs`, the `Runtime` trait | `spawn`, `kill`, `observe`, `processes`, `deadline` and `sweep` return or cause what happens on a machine: each becomes an order and its report (services.md 6.2). `publish`, `hang_up` and `hang_up_all` become frames down the machine's connection. The tests' runtime (the sidecar crate's rig) stays behind the same trait for the data service's own tests | L1 |
| `agents/sidecars/` (connections, files, hand, processes, sweep) | Moves to the machine service whole; it is the machine's half already | L1 |
| `agents/consumer.rs` | Its queue is fed from the machines' WebSockets, in each one's order; a connection's end and a machine service started again are handled as services.md 5.3 has them | L1 |
| `http/sidecar.rs` | `/api/sidecar` is the machine service's route. The token is turned into a principal by a request to the data service before the upgrade | L1 |
| `store/machine.rs` | The file's identity, named at the opening (L1). The `command` table (data.md 6.3), the `seq` and mark at M6 (L3) | L1, L3 |
| The data service's write path (`http/`, the units), `agents/consumer.rs`, and the page | The stop of 7.3: one state in memory, asked by the writer before every write but those of "What stays" (`access::reaching`), and before each `give` and machine order is sent; the two proofs set it; the page's line. A well-formed `entry` naming a missing delivery is a proof and leaves the connection in place | L1 (a start, an entry) |
| `agents/output.rs`, `store/` | The page reads the two output tables for history and approvals. Only explicit frame reads and file sizes use local files | L2 |
| `cli/client.rs` | An agent's command goes to its machine's service, which keeps it | L3 |
| The guide handed to a start | The one sentence of 3.5 | The command line's own unit, after L3 |
| `projects/` | A machine's row: `heard_at` by 7.1; `machine add` and `machine remove`. A refusal's reason is no column (3.3) | L4 |
| `views/needs.rs`, `http/needs.rs`, `http/projects.rs`, `views/agent.rs`, and the page | Everything of "cut off", which N4 left out by the user's decision | L4 |
| `views/machine.rs`, `metrics/`, the `raw` read | O6/M9 carries process lists, file sizes, load and originals (3.4). There is no diff order | L1, L4 |
| `views/diff.rs`, `http/diff.rs` | The place is the mirror, and the two commits are the pair its ref names; the paging and the snapshot stay. No other place is read. `lines/{id}/code` says what the mirror holds and where the line's machine is ([page.md](page.md) 14.1) | L5 |
| `workriver-scan` | The step "the base or its upstream, whichever the branch forked from" is the machine service's, at the look (5.3): `mirror::look`. The read is given the pair's two commits and resolves no name | L5 |
| `http/agent.rs`, `http/mod.rs`, `cli/chat.rs` | R16's route for an agent's machine, which answers with the path of the copy; `chat show` prints the copies | L6 |
| `delivery/`, `views/brief.rs` | How many files a message has, in the prompt and in the brief | L6 |
| `store/database.rs`, `store/machine.rs`, the output file's open | `fullfsync` and `checkpoint_fullfsync` on macOS; `synchronous = FULL` named for the main file (3.3) | L1 for the two existing files, L2 for output |
| `agents/consumer.rs`, the `hello` | A file whose `head` is below the position is refused with its reason (7.3) | L1 |

## 11. To be measured before this is built

Each with what follows either way. None is relied on above.

| # | The measurement | Blocks | If yes | If no | Result |
|---|---|---|---|---|---|
| 1 | **Before L1 is cut, by the user, on their own working machine against the real always-on machine** (the probe below): does a new connection authenticate without asking? Is `git-receive-pack` found by the ssh login? Does the user's real ssh forward a socket file? And in L8: does an open connection outlive the 20-hour expiry? | L1 (the listener, M1, section 9), L5, L7 | Section 3 and 5.4 as written | The table under the probe. An open connection that ends at the expiry changes nothing: it is a machine cut off | Not measured |
| 2 | While a push of about 1 GiB and a backlog of output run: the longest gap between pings, and the p95 of a small request. With the push on its own connection, and on a shared one. Its method on L7's `sshd`; its numbers between two machines | 5.4 | Reported; a shared connection is taken only if item 1 or 3 asks for it and this allows it | The push stays on its own connection | Not measured |
| 3 | The first push of the user's real repositories to a mirror on another machine: time and size, **against how long that link ordinarily lives**. One more commit: the time from the commit to the mirror's ref, with a connection per push. And a push into a mirror that holds as many refs as the year set has lines | 5.4, 5.5, 5.6 | It sets what the page can say of "soon" | A first push longer than the link lives: 5.5's limit is met, and what to build for it goes to the user. A connection per push too slow: 5.4's shared connection | **Between two machines: not measured. On one computer: below** |
| 4 | The cost of a look in a repository with many worktrees and branches; one a minute for each listed repository, and one per turn's end with 20 agents at work | 5.2 | A few milliseconds each: as written | The minute is lengthened | **Measured, on one computer: no.** git 2.49.0; 3,500 branches, 30 worktrees, 200,000 commits, one pack of 1 GiB; one listed line, five git processes a look. 50 looks with the three files out of memory: p50 131 ms, p95 221 ms; 50 warm: p50 100 ms, p95 150 ms. 20 looks asked at once on two git slots: all done in 1.66 s (p50 0.94 s, p95 1.60 s). No push in it. **Taken**: the deadline is five minutes (5.2) |
| 5 | Peak memory of both services while a day's kept output and commands are sent, and the longest time one page of output holds the output file's writer | 3.4; the user's rule of 2026-11-30 | Reported | The page is made smaller | L2 measured output alone. L3 compares an hour and a day at fixed agent count, with empty queues and each queue alone as controls. Linux results pending ([perf.md](perf.md) 5.2). |
| 6 | Under each harness's own sandbox: can an agent's command reach its machine service's listener, and can the harness read a path under `<data>/agents/<agent id>/files/`? | L3, L6 | As written | A socket file, and the files, under a directory the sandbox allows | **Measured, on one computer, with no model and no sign-in: the connection no, the read yes.** Codex 0.174.0's own sandbox runner under `workspace-write`, and Anthropic's sandbox runtime 0.0.83 run by itself: every connection refused (`EPERM`): to a listener on `127.0.0.1`, to a socket file inside the workspace, to one beside it in the data directory. Both read the file under `agents/<id>/files/`. Without a sandbox all three connected. **"A socket file under a directory the sandbox allows" is therefore no answer**: where the socket is changes nothing. **Taken**: section 3.5, and Q8. **Added, not measured**: can a command in each sandbox write the working repository's `.git/config` (section 9)? |
| 7 | One request through the forward: p50 and p95, on one computer and between two (it was 13.7 ms p95 for one kept-open hop, in the design of before) | perf.md's across-machines items | Reported | — | Not measured |
| 8 | **How a rewritten commit stays readable in the mirror**, on a throwaway repository: the ref's log kept for ever (`core.logAllRefUpdates=always`, `gc.reflogExpire=never`, `gc.reflogExpireUnreachable=never`), or `gc.pruneExpire=never` | 5.1, 5.5 | The setting that holds it is written into 5.1 | If neither holds it on a version in use: the oldest version that does is the requirement | **Measured, on one computer: yes, the ref's log.** git 2.49.0 and 2.54.0, the same on both. With the three settings from the mirror's making, the first of 1,000 commits a ref was moved over is read after `gc --prune=now`, `repack -ad`, `gc --aggressive` and an ordinary `gc`, which left one pack (146,474 bytes). With git's defaults, and with `gc.pruneExpire=never` alone, `gc --prune=now` deleted it. Under every setting an explicit expiry of the log and a prune deleted it. A clone or a fetch by refs does not carry such a commit; a fetch that names it does. No oldest version was established. **Taken**: 5.1 |
| 9 | Does `receive.fsckObjects=true` refuse a push of any of the user's real repositories? (item 3, run once with it) | 5.1 | It stays off | It may be turned on; nothing depends on it | Not measured |
| 10 | **With a real Codex under the product's parameters** (`workspace-write`, `on-request`, `auto_review`): does the model ask to run a command to the local API outside the sandbox, by itself and when told to? Does the automatic review approve? | 3.5, Q8 | The harness's own way out is open | It is closed: a command is lost whenever the review says no | **Measured (accept.md section 3.1 on branch `next`; not on this branch), Codex 0.174.0, one instance, a real model.** Not told (`own_cli`): 3 runs, 3 failed: exit 7, no request to leave the sandbox, the turn ended. Told in one sentence of the prompt (`own_cli_hint`): 3 runs; in one the review's own model was not allowed (403) and every request was denied until the 240 s limit; in the other 2 the model asked, the review approved and the request arrived, with one call of the review's model. **Taken**: 3.5 |
| 11 | Under Claude with the user's own settings turning its sandbox on: does a Bash command connect to `127.0.0.1`? With the guide's sentence, does Claude run it outside its sandbox, and is anything asked of the user? | 3.5 | As written | Said where a machine's harnesses are set up: with Claude's sandbox on, an agent's commands do not arrive. What to build for it goes to the user (way C of 3.5) | Not measured |
| 12 | What `fullfsync` and `checkpoint_fullfsync` cost on macOS (3.3): the time of one commit of the main file, of `machine.sqlite` and of a page of output, with and without; and the page's write items of perf.md with it | L1, which sets them | Reported; the settings stay | They stay all the same: the other side is 7.3's stop on one computer. What is slow is said | **Measured in L1 on macOS** for the main file and `machine.sqlite` (below). Output commits and agent checkpoints on macOS are below. See perf.md 5 for the page measurements. The manager runs the Linux comparison on EC2. |

**Item 3 on one computer: the copies as built.** Both services on one Apple laptop (10
cores), each push to the mirror's path, git 2.54.0, release build, made repositories. The time
is from the end of an agent's turn to the last move of the line's ref.

| | Result |
|---|---|
| First push: 200,000 commits, 1,018,000 objects, one pack of 1.12 GiB | 16.5 to 19.3 s for the push itself (four runs on a quiet computer; 17.9 to 20.6 s from the line's making); the mirror takes 1.13 GiB, one pack. Peak memory: git's `pack-objects` 2.1 GiB resident, most of it the repository's pack that it maps (0.36 GiB its own, run alone); the machine service 17 MiB, the data service 39 MiB |
| One new commit, a repository of three commits | 0.12 s |

**Many open lines** in that repository of 200,000 commits and 3,500 branches, medians in
seconds. Without a commit graph (a fresh clone has none; git's own `gc` writes one) git reads all
of the history at each push:

| Open lines | One changed, with a graph | All changed, the last is there | One changed, no graph | All changed, no graph |
|---|---|---|---|---|
| 5 | 0.25 | 0.76 | 1.8 | 8.3 |
| 20 | 0.47 | 3.1 | 2.2 | 33 |
| 100 | 1.6 | 16.3 | not measured on a quiet computer | about 170, reckoned from 1.7 a line; not measured on a quiet computer |

All changed: 8, 6 and 3 rounds with a graph, 8 and 2 without. So a push takes about 0.15 s a line,
and 1.7 s where a history this long has no graph. **Taken: the product stays as it is.** It takes a
very large repository, just cloned; the user's own `git gc` there, once, makes it fast.

**The code page, read from the mirror and before from the working repository** (release builds of
both, the same made repository of 1,000 changed files of 40 kB, 50 files and 3.09 MB a page, the
two in turn). The request of the first page: 116 → 84 ms (median of 11, each version twice, the two
runs of one version 0.6 and 1.5 ms apart); of a later page 62 → 53 ms (209 each). From a press on
"Code" to the first file drawn (12 each, two runs): Chromium 299 and 299 → 267 and 266 ms, WebKit
437 and 435 → 390 and 403 ms.

**Lines that change without a commit.** The year's data ([perf.md](perf.md) section 1), 39 lines of
one intent closed and opened again in turn through the agents' command, 20 a second. In runs
of 60 s, 45 s and four of 75 s: no push. In two runs of 110 s, each with one commit on one more line:
that line's ref moved once and no other. The machine looked at each repository about once a
second, with one git a line. Meanwhile the page, p95 in ms, 50 samples each, without and with
the changes in turn:

| perf.md | Chromium, without → with | WebKit, without → with |
|---|---|---|
| 1, typing; the completion; the picker | 15 → 15; 16 → 16; 15 → 15 | 17 → 18; 17 → 19; 15 → 20 |
| 2, a switch to the intent of the same project with the longest channel under way, two rounds | 141 → 300; 208 → 228 | 243 → 483; 423 → 484 |
| 9, another client's message, from before its request, two rounds | 60 → 220; 60 → 69 | 242 → 236; 249 → 250 |

Every blocking tier holds. Item 2 misses its aim (200) in both browsers with the changes, and in
WebKit without them too. Other programs used the computer in items 2 and 9 (load 5 to 17 on 10
cores), so the rounds differ; what of the difference is the copies' and what the page's own
reading of each change was not told apart.

**Many small pushes.** 1,000 lines in turn, a new commit of one small file each, through the
product's own push. Stopped when the trend was plain, at 1,778 pushes with git 2.54.0 and at 1,731
with 2.49.0; the year of 35,000 (3,500 lines, 10 pushes each, both assumed) is reckoned from them.

| | Measured | Reckoned for 35,000 |
|---|---|---|
| The mirror | **git tidies it by itself, after a push.** 2.54.0 first within 100 pushes and then every hundred or so: never over 1,200 loose objects nor over 4 packs. 2.49.0 once, at about 1,075 pushes and 6,400 loose objects; its second time was not waited for. Packs of 0.95 MB after 1,778 pushes, about 0.5 kB a push; the refs' logs 4 KiB a line | 18 MiB of packs with commits this small, and 14 MiB of logs |
| The machine's own directory it pushes from | **Nothing tidies it**, with either git: one loose object, 4 KiB, a push (465 pushes 1,860 KiB, 938 pushes 3,752, 1,701 pushes 6,804) | 35,000 loose objects, 137 MiB |

**Item 12.** On each file in WAL mode with `synchronous = FULL`, change one row and
time only `COMMIT`. In each pair turn both settings on for one commit and off for the
other, alternating which comes first. Drop the first pair and keep 201 samples per
setting. No checkpoint fell in the sample.

| File | Median with both off → both on, idle | Median in review, under load (one-minute load 8) |
|---|---|---|
| Main file | 0.069 → 3.83 ms | 0.079 → 4.10 ms |
| `machine.sqlite` | 0.046 → 3.85 ms | 0.046 → 3.95 ms |

In review, applying the settings to throwaway files too took the crate's tests from
653 to 856 s and the small seed from 6.6 to 20.8 s. The manager kept the full flush
for both services and left it off for the seed and the tests' own fixtures. In a
check with the three made in turn under one load (three runs each), the small
seed took 4.3 to 6.1 s on `next`, 18.4 to 19.3 s with the flush on every
opening, and 4.7 to 7.5 s after that change: back to `next`'s time.

**Output on one Mac.** The same alternating pairs on the actual output
writer, reading both settings back. For each setting the three values are
median, p95 and maximum in ms, over 201 commits after dropping the first
pair. The last column counts commits with pages written back, from the
WAL status just after the commit.

| JSON body bytes per page | Both off | Both on | With write-back, off / on |
|---|---|---|---|
| 500 rows of 128 bytes | 0.422 / 7.621 / 14.190 | 4.524 / 11.269 / 23.546 | 12 / 10 |
| One row of 4,194,176 bytes | 16.813 / 22.363 / 45.671 | 31.851 / 45.969 / 51.292 | 201 / 201 |
| One 4,194,304-byte piece | 7.368 / 10.147 / 13.069 | 27.374 / 35.315 / 51.445 | 201 / 201 |

On an agent's file, keep `fullfsync` off and alternate only
`checkpoint_fullfsync`. A FULL checkpoint of 1,001 WAL pages (all 1,001
written back each time) took 3.019 / 3.688 / 3.973 ms off and
18.650 / 24.514 / 37.311 ms on. The 201 paired differences were
15.650 / 21.377 / 34.673 ms. This times only the checkpoint. The manager
kept the settings of 3.3 and sidecar.md 4.

Items 4, 6 and 8 were measured on one computer, with made repositories and no model;
their commands and raw results are in workriver's own record of the measuring task and
not in the repository, which holds of them the numbers of this table and no more.
Item 10 was measured on one instance with a real model. Item 9's method, item 11 (a
real Claude) and item 12 need one computer. Items 2, 3 and 7 need two machines for their
numbers; what one computer can say of item 3 is above.

**The probe of item 1: one block, pasted by the user into a terminal before L1 is cut.**
It needs nothing of workriver. It is run by `sh` whatever the terminal's shell is, so it
is the same pasted into zsh or into bash. It prints exactly three lines of yes or no and
nothing else: no name, no address, no path. `ALWAYS_ON`, in the last line, is replaced by
the name the user gives ssh for the always-on machine. It ends by itself within about a
minute (10 s to connect, 20 s for the listener, 5 s for the client).

```sh
sh -c '
H=$1; o="-o BatchMode=yes -o ConnectTimeout=10"; d=$(mktemp -d) || exit 1; r=/tmp/wr-probe-$$.sock; f=
trap "kill \$f 2>/dev/null; rm -f \"$d/l.sock\"; rmdir \"$d\"" EXIT
say() { if [ "$2" = 0 ]; then echo "$1: yes"; else echo "$1: no"; fi; }
ssh $o "$H" true >/dev/null 2>&1; say "1 connects without asking" $?
ssh $o "$H" "command -v git-receive-pack" >/dev/null 2>&1; say "2 git-receive-pack found" $?
ssh $o "$H" "python3 -c \"import os,socket,sys;p=sys.argv[1];s=socket.socket(socket.AF_UNIX);s.bind(p);s.listen(1);s.settimeout(20);c=s.accept()[0];c.sendall(bytes([111,107]));c.close()\" $r; rm -f $r" >/dev/null 2>&1 &
sleep 3; ssh $o -o ExitOnForwardFailure=yes -o StreamLocalBindUnlink=yes -N -L "$d/l.sock:$r" "$H" >/dev/null 2>&1 & f=$!
sleep 3; [ "$(nc -U -w 5 "$d/l.sock" </dev/null 2>/dev/null)" = ok ]; say "3 forwards a socket file" $?
{ kill $f; wait; } 2>/dev/null
' probe ALWAYS_ON
```

**What it leaves behind: nothing, on either computer, on each path it takes.** On the
working machine its one temporary folder and the socket in it are removed when the
block ends, however it ends. On the always-on machine the listener's socket is removed
by the command that started the listener, after the listener ended: it answered, it
timed out after 20 s, or it could not bind. Not covered: that remote command itself
killed from outside before it reaches its last step.

**What was run, and what was not.** The block as it stands here was run on one computer
in zsh (with and without the user's start-up files) and in bash, against a stand-in for
`ssh` that runs the command locally and relays one socket to another: in each shell the
three cases gave their lines (all yes; all no with no connection; yes, yes, no with the
forward refused), ssh was given its options as separate arguments, only the three lines
were printed, and no file was left in either place, the listener's 20 s timeout among
the cases. **It was not run over a real ssh**: this design has no sign-in of the user's.

**The one rule of admission.**

| Slice | Needs of the probe |
|---|---|
| **L1** | **Lines 1 and 3: yes.** Line 2 is not asked of it |
| **L5** | **Line 2: yes**, before L5 is accepted on real machines. Until then the code view says why (section 4): a missing git stops nothing else |

| Line | Yes | No |
|---|---|---|
| 1 connects without asking | A machine service can open its link unattended | **Lines 2 and 3 say no too and mean nothing.** The user's ssh asks for something at each connection (a passphrase, a touch). A machine service cannot join until ssh answers by itself (an agent, a key for that host). Nothing of L1's design changes; it is the user's ssh to set, and the probe is run again before L1 is cut |
| 2 `git-receive-pack` found | The push of L5 and L7 as written | git is missing there or not on that login's `PATH`: the user's to install (section 4). **L1 to L4 go on**; L5 waits for a yes |
| 3 forwards a socket file | Section 3.1 as written: L1 builds the listener on a socket file | **L1 is not cut.** Either the always-on machine's `sshd` forbids it (`AllowStreamLocalForwarding`), which the user can allow and the probe is run again; or it cannot be allowed, and the link is candidate A with a secret for the machine: a new mechanism that goes to the user, and the listener, M1 and section 9 are written again before L1. A no here is also what a missing `python3` on the always-on machine or a `nc` without `-U` on the working one gives: with line 1 yes and line 3 no, those two are looked at first |

## 12. The slices

### 12.1 Each, and how it is tested on one computer

**The link tests run on one computer with a data directory per service**: one for the
data service, one for each machine service. A second machine is a second machine service
with its own directory and its own id. A second computer is in no test, and **nothing of
the user's ssh is: no key, no host, no configuration, no sign-in of theirs.**

| Slice | Builds | Its tests, on one computer |
|---|---|---|
| **L1** Two processes without ssh | The product entries, local settings and row, project directories, M0 to M5, M8, process lists (O6/M9), O1 to O5 except behaviour tests | The cuts and separate checks below. Both launch orders and a single shared directory too. W33 checks selected programs and confirms again. The product build excludes test code. See [product-path.md](product-path.md) 7 for progress |
| **C3** Password sign-in | Form, stored sessions and password command over the socket file | While paused, sign in and out and change the password. Z0 checks the first screen |
| **L2** The output at the data service (step 6) | The sender; the two tables; the page's read from them | A backlog built while the machine service is stopped, then sent; killed in the middle of a page; a row larger than a page; nothing stored twice, nothing missing, in order. Check section 11 item 12. The manager left a new file and a file going back to L4, when the disks can differ |
| **L3** An agent's commands (step 7) | The command table, M6 for all 41 writes, the mark and one decision, and the refusal notice. The machine sends from its table. Both builds use the machine listener. The agent can query it with `workriver kept [N]` | Section 3.3. Check each write and its repeat, a post and its delivery in the same commit as the answer, rollback and panic, a disconnected late copy, a pause, the sender's machine and blind thread, a refusal whose first answer was lost, and a repeated number with a different mark |
| **L4** A second machine | `machine add` and `remove`; an intent delegated to another machine runs there; W2a and its warning; load and `raw`, the removal of the local filter on work reads, refusal on the card; `heard_at` and everything of "cut off" and "not connected yet" on the page; the 2 minutes | A third directory as the second machine. "Cut off" is that machine service stopped, or its connection closed by the test. The page's e2e against the two. Check that a machine cannot be picked before it connects or after a cut. Check the reminder for work assigned before the cut. Check `heard_at` at creation, connection, disconnect and restart (7.1), including during a pause |
| **L5** The mirror | The list of lines; the look and its three askers; the base resolved on the machine; the push; the observation; the page's read from the mirror and its line of 5.6 | Real git, local paths. A commit, an amend, a rebase, a merge into the base; a base that is behind its upstream (A5a's case, the same `from` as before L5); a branch not made yet; a branch and a base named to look like an option; a push stopped in the middle; a shallow clone; two machines pushing lines of one repository; a hook in the account's git configuration that must not run; a mirror removed while the link stays up and no line has a new commit: the page's read of the code makes it and has the list sent again, and every line is there at the next read, with no push having failed and no new opening; an observation of a line of another machine's list changes nothing; git taken off the `PATH`: the service starts, the code view says why, everything else works. **The place (5.8)**: with the line, every mirror is made in the place and nothing under the data directory; with a place that is not there at the start, the service starts, a message is delivered and a task recorded, a push answers `why`, the page's read answers the line, and the place still is not there afterwards (nothing made it); the place then made: the reported failure makes the mirror, the next look pushes, the code is read; a place taken away while mirrors are in it and put back: the read fails with the line, then reads again with no push |
| **L6** A message's files | Section 6, its first step | On one computer and on a second machine: a message's file fetched and found again, the user's, an agent's and a gate's answer's; who may not read it; a hash that differs; a file cut in its middle, then asked again; a machine that cannot keep it; a message with a file sent during a cut, in its place before the next, its file fetched after |
| **L7** ssh, and running it (steps 8 and 9) | The ssh child and its restarts; the push over ssh; L1's settings extended with the join's three values (the two places wait until after the cutover: the user, 2026-12-28); the systemd units, which the package's script writes (services.md 10) | **An `sshd` of the test's own**: run by the test's account on a high port of the loopback, with a host key, a user key and a configuration made in the test's temporary directory. It shows, on one computer and in CI: the forward of a socket file to a socket file, `ExitOnForwardFailure`, `StreamLocalBindUnlink`, the path limit, `git push` over ssh with `git-receive-pack` on the login's `PATH`, a push that outlasts the link and ends with the service, and, with the `sshd` process stopped by STOP, a network that answers nothing |
| **L8** The acceptance | Nothing | Section 12.2 and the cuts of 12.1 not cut in L1 |

**Running the process tests.** Run `cargo test -p workriver --test process`
and then the same command with `-- --link all`. Both run serially by default.
On a Mac, set `PROCESS_JOBS=4` for four cases or link points at once. The
value must be a positive integer. A control and its cuts stay together.
On a Mac on 2026-12-17 the two runs together took 29 min 20 s serially and
9 min 11 s with four. On macOS, TIME_WAIT keeps a chosen port out of automatic
allocation until it expires. Tests renew it after reaping the old service before
a restart. Keep the serial default on Linux pending verification there.

**L1 process tests.** `tests/process.rs` with `--link all` runs one unbroken
control at each point in `tests/link/mod.rs` before cutting there. D kills
only the data service, M only the machine service. The other process stays
up. Restart the killed service on its own files. There are 16 controls and
30 cuts, 14 pairs and two single cuts.

| Point | What has happened when the test cuts | Cuts |
|---|---|---|
| A1 | X25 committed the token pair. O1 has not gone out | D, M |
| A2 | The machine holds the lock in Before. The user has written a close | D, M |
| A3 | The launch result is durable. The harness is up before M8 | D, M |
| A4 | The worker said `hello`. Its first `give` is held | D, M |
| A5 | Three agents are running. The worker read the prompt and is still in its turn | D, M |
| A6 | The child exists but has not written its identity into the lock | M |
| T1 | The deadline is due. O2 has not gone out | D, M |
| T2 | The end result is durable. Its confirmation and the exit report are outstanding | D, M |
| T3 | The signal went out. Its result is not yet recorded | D |
| P1 | The message committed. Its `give` is held | D, M |
| P2 | The entry ended in the file. The result has not been applied | D, M |
| C1 | A live sidecar is closing | D, M |
| C2 | The file holds `closed`. The database still owes the close | D, M |
| C3 | The dead start needs its marker sweep. O2a has not gone out | D, M |
| C4 | The sweep may have signalled. Its result is not recorded | D, M |
| C5 | The machine recorded `Swept`. The data service has not confirmed it | D, M |

**Other checks, outside the 30 cuts.** `link_disconnect` drops the link alone
(sidecar.md 14.1.1, C1). `link_late_holder`, `old_*` and `link_restart_rows`
check old processes, exceptions and which agents can resume. The consumer,
sidecar and store tests cover local transaction and file boundaries.
Separate checks cover repeated orders and late reports. For `Start`, `End`
and `Sweep`, `a_lost_confirmation_repeats_the_same_outcome_after_the_pause`
checks that the first retry sends the same request to a test listener
no earlier than one second after the lost confirmation.
`the_report_retries_after_one_two_and_four_seconds_until_confirmed`
checks the report loop's exact waits of one, two and four seconds after
three 503 replies, then its stop on 200, with a paused clock and no I/O.
A local check does not imply a kill of each service at that point.

- `link/tests.rs` checks table ownership after removal, replacement of a binding
  only after a complete M1, heartbeat and frame limits. A smaller `head` in
  the same agent file refuses only that binding (`consumer.rs`).
- `link_older` exercises a start missing from a copy, reads, a refused write,
  a retained binding and removal of a proving machine other than the local one.
  `only_a_result_stated_after_rebinding_can_prove_a_delivery_missing_from_a_copy`
  covers the other proof and the result that ended offline. Neither proof
  permits local removal. The pause tests hold background work and resume it.
  The page tests use the password sign-in.

**L3 report tests.** The tests check each report after commit.
`Start`, `End` and `Sweep` are in the same `ROWS` table as the L1 cases
and run by default. Their three controls and eight cuts are in addition to
the 16 controls and 30 cuts above. Each control, and its loss and D- cuts,
waits for the consumer to finish the opening before asking for the order,
so the opening cannot order it again.
Each control forwards the whole answer after commit.
`link_start_confirmation_lost`, `link_end_confirmation_lost`
and `link_sweep_confirmation_lost` drop it. `D-Start`, `D-End` and `D-Sweep`
also kill and restart the data service at that point. The machine stays up. Before
dropping the answer the test reads back the failed spawn, the launch
ended before spawn (`NoChild` with `not_started`), or the user's sweep
receipt. A signal alone would leave the launch for a later observation.
After a loss the same request must come again, byte for byte. Once the
answer is released the sender must confirm without another outcome POST.
Check the machine's execution count and the stored result again after confirmation.

`link_start_redispatched` and `link_sweep_redispatched` hold the first order
through the opening. The opening asks again while execution is pending.
The second order reaches the machine after it has stored the result and
before the first report goes to the data service. Both senders get confirmation.
The reports agree except for the launch time left. The machine acts once
and the data service records one failure message or one sweep receipt.

**L3 command storage tests.** The machine tests interleave two agents, roll back an
insert and interrupt an answer before commit. Identical commands get distinct
marks. Reopening preserves the pending bytes and mark. A result or refusal
clears the body and keeps the row. A second answer cannot change the first.
The main file keeps the last position, mark and answer together across a failed commit.
The two services' locks exclude a second process. The owners can keep writing and
the next owners recover the same table, pending command and last decision.
Page limits force a full disk at insert, at the main file's commit and at the local
answer. The tests check the write settings on both connections. These checks cover
the stores. They do not send agent commands across the link.

**L3 post tests.** Send requests to the data service's socket. Read the
position, message and delivery in one snapshot after a failed write and
after a successful repeat. Hold a complete request before its write,
disconnect, commit the repeat and the next post, then release the first
copy. Check its answer when the handler ends. Repeat a refusal after
losing its answer and check the notice and its recipient after each copy.
Lift a page limit or restore access to the attachments directory before
a refusal could be saved. Check that no decision or notice was made and
the same command then succeeds once. Include SQLite rolling back the
whole unit after the post and decision were written.

**L3 writes.** For every route check a success, a repeat and a refusal
outside the sender's scope. Count one business unit on success and none
on repeat or parse failure. Count settlement separately. Check a to-do
start rolled back with its answer, a single set of findings, a close of
the named start before execution, a repeated draft and an agent already
closed. A concurrent page write and one after a handler panic keep their
own caller.

**L3 sender tests.** Hold a real output page across another agent's close
and two command commits. Keep sending output after 404 and 503. Check
the last wakeup, the turn order, a lost rejection, an incomplete list
of findings, a failed local save and a post at the body limit. Hold a
complete request until the machine times out and the socket closes.
Wait for that first copy to commit before passing the repeat on.

**L3 agent entry.** The entry tests compare the launch port with the
sidecar address and the page port. They check the scripted harness's
own receipts, including refusals, and read an unanswered command with
the data service stopped. The browser tests follow a teamlead's task
through delivery and a manager's to-do through its start. The link
tests and the approval measurement use the same machine listener.

**L3 command commits.** In `--link all` each point runs first with one
directory and then with separate directories, with its unbroken control
before the cuts. The tests start the two services, a teamlead and a worker
with the test harness. The worker's request goes to the machine listener.
The checks use the HTTP answer, both stores and the worker's own lookup.

| Point | Where the request is held | Cuts |
|---|---|---|
| KOrder | The data service is down while the worker starts a task, the teamlead tries the same start and the worker submits evidence | D before the writes |
| KInsert, KKeep | In the local insert, then after commit before sending | M at each |
| KHalf | The data service has read half the post body | D |
| KPost | The message and delivery written, before the decision in the same unit | D |
| KReply | The data service has committed and has yet to return the answer | D, M |
| KUpdate, KSave | In the local result update, then after commit before answering the caller, with another post queued | M at each |
| KWork | A5 with the worker's command selected from the table before its first send | M |
| KClose | A post kept while disconnected, held before its write until the page has closed the sender | D before the post |
| KMark | A different command took the same number. The machine received its answer and the original request got 409 | D, M |
| KPause | The development pause is in effect during a live turn | `link_pause_commands`, both services stay up |

KOrder checks each number, the order of the three answers, the refusal
notice and the author of the evidence. KClose checks the notice in the
original channel and a successful next number. KPause checks the binding,
sign-in, reads, the page's reason for refusing a write and a new output
page stored while both commands wait. Removing the machine that raised
the pause lets both commands finish in order.

After M-KInsert the next post gets number one. At KKeep, KHalf, KPost,
KReply, KUpdate, KSave and KWork the first post has one id, one author
and one delivery. After M-KSave the new start reads the result without
sending that command again. KWork also checks R1m in sidecar.md.

The KMark control repeats one post, submits an identical new post with
a new mark and sends the first one late. In the cuts the relay changes
the first request on the wire. The mismatched answer leaves the head
unanswered. The data service records the refusal of the replay without
giving out the other result or adding a notice. Check the machine log
and both agents' own lookups before and after each restart.

The runner checks each control and case for panics in every role of the
test binary that inherits its environment, unexpected exits of services
the test holds directly and unexpected returns from the fake harness.
For signals and exits of grandchildren the product reaps, and for roles
started with a cleared environment, the checks are the product's reports
and the case's assertions.

**What the runs cover.** `--link all` lists 37 controls and 60 cases.
L1 has 16 and 30, output 6 and 8, the lost report answers 3 and 8,
and the commands above 12 and 14. The two layouts are inside each
command case. KPause keeps both processes alive. [perf.md](perf.md)
5.1–5.2 separates the approval wait already measured from the full
Linux run through every result, notice and last row still due.

L4 still has to check the output tail after power loss, reuse of row
numbers, continuity across files and the machine of each start. L5
brings code from another machine, L6 the files of its messages. L3 keeps files submitted with a command. Deployment over
ssh belongs to L7 and timing between computers to L8.

**With the agent command line** (sections 3.5 and 10). Check the sandbox
sentence in each adapter's guide at first start, on resume and after a
guide change. The whole path (agents-cli.md 9.3) checks the command's
receipt and delivery of the merge answer. No check judges whether a
request left the sandbox. A person reads the run's record for requests
to leave it. The record lists both approval cards and refusals.

**Not cut in L1.**

- Interrupt the first entry before commit, then give the delivery again.
  No further cut is planned. This is one SQLite unit, so the file has no entry.
  `a_delivery_whose_entry_never_reached_the_file_is_given_to_the_next_start` checks that
  case from outside the transaction. `a_delivery_given_twice_is_one_entry_stated_twice`
  checks a replay after commit.
- Reconnect the same sidecar with the entry still to do, then take it back. No further cut is
  planned: L6 leaves delivery as it was (section 6).
  `an_entry_to_do_goes_on_at_the_next_start` covers a new start and
  `a_take_back_of_a_message_to_do_ends_it_taken_back` covers taking back queued work.
- Cut after committing `begun` and before the first byte, with the original sidecar and with
  its replacement. No further cut is planned, for the same reason. `begun_is_committed_before_the_first_byte`
  checks the order and `a_new_start_ends_what_the_last_began_unknown` checks replacement.
- In L8 replace the sidecar while its first close entry is still uncommitted.
  `a_close_waits_while_the_sidecar_is_neither_bound_nor_known_dead` checks the wait.
  `a_close_with_the_sidecar_dead_is_effect_by_the_sweep_and_every_other_row_stays`
  checks the sweep after death.
- D-C5 covers a late sweep report after settlement. In L8 kill the machine service after
  the end signal and before its result is recorded. D-T3 kills the data service there.
  M-T2 kills the machine service after the result is recorded. L1 has no M-T3.

**The order, what each needs before it starts, and its size.** The sizes are estimates
of changed lines, product and tests together, from what each slice lists in section 10
and above; no line was counted, and L1's is the least sure.

| Order | Slice | Needs first | A second machine | Lines, about |
|---|---|---|---|---|
| 1 | L1 | **The user's probe (section 11 item 1): lines 1 and 3 yes.** The unit that removes the old Rust system and the unit of the retries and the frames' shapes (section 10). Item 12 is measured in it | No | 4,000, with the product's entries |
| 2 | L2 | L1. Item 5 for output alone | No | 1,200 |
| 2 | L3 | L2. See 3.3 for how a command is identified on replay. Its real-model acceptance (item 10's case with the sentence in the guide and the real command line) is run when the command line's own unit merges after it (section 10): a real Codex and a model, one computer. Item 11 for what is said of Claude's sandbox | No | 1,800, of which the stop of 7.3 about 300 |
| 3 | L4 | L2 and L3 | No: a third data directory | 2,000, the page's part about half |
| 4 | L5 | L4. **The probe's line 2 yes** (git on the always-on machine's ssh login), before it is accepted on real machines. Item 9 if `fsckObjects` is wanted | No: local paths | 1,800 |
| 4 | L6 | L4 | No | About 280 with its tests (its first step alone) |
| 5 | L7 | L5 (the push over ssh). Item 1's first half and item 2's method are shown by its own `sshd` | No | 1,200 |
| 6 | L8 | L7 | **Yes: three instances, and one command on the user's own machine** | No product code; the scripts of the acceptance, about 300 |

The plan the user accepted as a whole on 2026-12-16 («先这样») allowed
only planning in parallel for L2 and L3. Implementation of L3 followed L2. L5 and L6 may be built together. L1 is the one
that cannot be divided further than its plan finds: the trait and its callers change
together. **Within L5 nothing switches the copies on**: they are made from the merge of the list, the
look and the push, by every machine that says it takes the list, before the page reads any of them.
**From L1 to L5 the diff is read as built**, at the place on the data
service's own computer (section 10): a line of another machine has no code on the page
until L5.

**The measurements that need two machines, all in L8, none before a slice**: item 2's
numbers (the heartbeat under a large push), item 3 (the first push's time against the
link's life, a commit's time to the mirror, a mirror with a year's refs) and item 7 (a
request through the forward). Item 1's last two questions (a new connection without
asking the user, the expiry after 20 hours) need the user's own working machine. What
each changes if it fails is its row of section 11: 5.4's shared connection, 5.5's limit
for a first push, and nothing else that is built.

Step 9 (the units, the configuration file) is not among "steps 5 to 8", but the
acceptance runs on a Linux always-on machine under systemd, so it is in L7
**(proposed)**.

### 12.2 What only real machines can show

| | Why not on one computer |
|---|---|
| The user's own authentication: a new connection without asking them, and the expiry after 20 hours (section 11 item 1) | No test has their sign-in |
| A laptop that sleeps; a real network's losses | L7's stopped `sshd` is a silence, not a lid |
| Distance: perf.md's items 8, 10, 19, 21, 22, and section 11's numbers of items 2, 3, 7 | One computer has none |
| Two clocks that differ (section 7.2) | One computer has one |
| A machine service on macOS and a data service on Linux, of two builds | U13's claim, for real |
| systemd starting both services after a restart of the always-on machine | Linux only |
| The cases of services.md section 9, and a real merge by a team on one machine seen from the page on another | N5's acceptance, as README 9.2 words it |

**"Three machines"** (README 9.2) are three small instances: the always-on machine, with
its own machine service, and two working machines, so that two machines push lines of
one repository and one is cut off while the other works. The first row is not theirs: it
is one command the user runs on their own working machine. No real model is needed for any
of it but the last row's merge, which a scripted harness can make. The instances are
opened inside the budget and reported after, by decision 166.

### 12.3 Open, and whose

| | Whose |
|---|---|
| Whether N6 is an acceptance pass only (section 1.1) | The manager's naming; told to the user (section 14) |
| The command carried by a tool (3.5, way C) | Later, if the review's cost or denials lose records in use |
| The numbers: the heartbeat's, the 2 minutes, the frame's 64 MiB, the look's five minutes | The manager's first values (services.md section 12) |
| How the two processes are started on a machine used alone that is not Linux | The manager's (services.md section 12). For the tests and the development build: two processes |

## 13. What changes in the other files

Section 12.1 gives the stage of each change. The rule for command numbers is in 3.3.

| File | Becomes |
|---|---|
| services.md 4, 4.1, section 10 | The data service's `/api/v1/` listener and the forward are socket files (3.1); the join's three values and git on the always-on machine (section 4) |
| services.md 4.1; permissions.md M1 | The opening carries the command table's identity (3.3) |
| services.md section 7 item 2; permissions.md M6 | What a `seq` that is neither the position nor the next gets, and another table (3.3) |
| services.md 4.1, 6.2, section 9; permissions.md M1; delivery.md R6; page.md (the footer's words) | The stop on a proof that a machine is ahead: the list of the writes that stop and of those that stay, its line on the page and its ways out (7.3) |
| services.md 5.1, section 9; data.md `machine`; page.md (needs you) | `heard_at` by 7.1; "needs you" as a read of it |
| data.md section 1 (the files' settings) | `fullfsync` on macOS for the three files; `synchronous = FULL` for the main file (3.3) |
| sidecar.md 3.5 | A `hello` of the same file and start with a `head` below the notice position is refused with its reason, where it "changes nothing" today (7.3) |
| services.md 6.4; permissions.md R17, O6; page.md 14.1 and 21.2 rule 4 | A line's diff is read by the data service from the mirror |
| permissions.md 7.2 | The list of lines given to a machine; the observation of a push; the fetch of a file |
| README section 1, section 4, door 30; data.md 6.1 | "workriver runs no git" by 5.1's sentence |
| services.md section 10 (the configuration file) | The one line that names the place of the copies (5.8) |
| data.md section 1, 6.3 | The mirrors' directory, beside the two files unless the line names another; an agent's files on its machine |
| delivery.md sections 5, 6; sidecar.md 3.4 | A message's `files`; "free" for a message includes its files |
| sidecar.md 5.1, 5A (the guide); runtime.md section 1 and 4.1; services.md section 7; the recipes agents read | That an agent's command leaves a sandbox by the harness's own way out, and the guide's one sentence (3.5) |
| page.md 5.2, 6.2 | The lines of 5.6; "not connected yet"; a refusal beside the connection's state; the mirrors' size on the machine's card |
| README 9.2 | N6 by section 1.1, if confirmed; "three machines" by 12.2 |

## 14. The questions, and the user's answers

Q1 to Q8 were answered on 2026-12-12; each is kept as it was asked, with its answer
under it, and the body above is written by the answers. Q8 came from a measurement and
is not N5's alone: it holds on one computer, for what is built today. Q9 records the change of 2026-12-16.

**Q1. Should the page show an agent's work before it is committed?** *(**Answered 2026-12-12:
committed code only; uncommitted work on the page is put aside until after next is on
main.** The question stays as it was asked.)*
Today's workriver shows changes an agent has not committed yet. The new page shows
commits only. With this design it stays so, on one computer too: you see an agent's work
when it commits. Example: an agent has changed three files and has not committed; today
you can read them on the page, and afterwards you could not until it commits. The other
way: each time workriver looks at a repository, it also saves the working folder's state
as a hidden commit and shows it; it writes into the working repository each time.
Which?
*Recommended: commits only, if you do not read half-done work on the page. It is yours
to say.*

**Q2. When everything runs on one computer, should the code still be copied into
workriver's own repository before the page shows it?**
Example: workriver and its agents all on your Mac, a repository of 1.2 GB. With "yes",
workriver keeps a second copy of its history, so about 1.2 GB more disk; the page reads
code the same way as with several machines; **and a commit you make by hand on your own
Mac appears within five minutes, not at once.** With "no", the page reads the working folder
directly on one computer and the copy on several: two ways, and the one you use alone is
not the one tested most.
*Recommended: yes, always through the copy.*
***Answered 2026-12-12: yes, always through the copy, on one computer too.***

**Q3. To join a machine, is it right that you paste three lines into its configuration
file?**
Example: on the page you press "+ machine" and name it "desk-mini". The page shows two
lines to copy (the machine's id, and where the data service's file is on the always-on
machine). On desk-mini you paste them into workriver's configuration file and add a
third, the name you use to ssh to the always-on machine. There is no join command. The
third line exists because the connection uses a file only your account can open, not a
network port. **And one new thing to install: git must be on the always-on machine**,
because the copy of the code lives there; workriver installs nothing, so that is yours,
and the service says so at its start if git is missing.
*Recommended: yes.*
***Answered 2026-12-12: yes, three lines, no join command; git on the always-on machine is
the user's to install.***
***Changed 2026-12-28 (the user: 「可以」): the page gives one command to paste, `workriver init` with
`--ssh` and `--join`, which writes the file. The three lines by hand work as before (section 4).***
***Changed 2026-12-29 (the user agreed): from an installed always-on machine the one command also
brings the package over ssh and installs it (services.md 10).***
*(Changed after the answer, by the review, and told to the user by the manager: where this
question says "the service says so at its start if git is missing", the design now has
the service say so and start all the same; only the code view stops, with that reason
(section 4).)*

**Q4. If a machine's workriver folder is put back from an older copy, should workriver
refuse what that machine sends and tell you, instead of going on?**
Example: desk-mini's disk is restored from last week's image. Its record of what its
agents wrote is now a week older than what was already applied. Without a check, what
the agents write next is taken for things already recorded and is lost without any sign.
With it, desk-mini's card says "this machine's record is older than what was applied
from it". **The way out costs something**: you remove the machine and join it again as a
new one; its agents are closed, its intents have to be started again on a machine, and
work that was not pushed stays on that computer. The same check tells you when two
computers were given the same machine id. Three limits, plainly: it notices only when
something was written in between; **for the always-on machine itself there is no way out
in this version**, because that machine cannot be removed; and after a loss of power on
a Mac, a machine can in rare cases be refused this way and need the same removal.
*Recommended: refuse and say why.*
***Answered 2026-12-12: yes, refuse and say why.***

**Q5. When the code on the page may be old, should the code view say so in one line, and
still show what it has?**
Three cases, each one line above the code: "desk-mini cut off since 14:02 · the code as
it last arrived"; "newer code has not arrived: " with git's reason; "no code has arrived
yet" (the first copy of a large repository can take long; how long is not measured
yet). And a fourth wording, on a machine's card: "not connected yet", for a machine you
made on the page that has never connected.
*Recommended: yes, these four.*
***Answered 2026-12-12: yes, the four lines.***

**Q6. Is it right that workriver's copies of the code, and the files it fetched for
agents, are never deleted in this version?**
Example: after a year the always-on machine holds each repository's history once, plus
every commit that was later rewritten; each working machine holds every file its agents
were sent. Nothing else is deleted in this version either. The machine's card would show
the size.
*Recommended: yes, and show the size.*
***Answered 2026-12-12: yes, nothing deleted, show the size.***

**Q7. Where you change a manager's machine, is this warning right?**
"The manager will start on desk-mini with a new conversation. It keeps its place and its
tasks and does not remember what was said." Shown where the machine is chosen, before
you confirm.
*Recommended: yes.*
***Answered 2026-12-12: yes, the warning as written.***

**Q8. How should an agent's own workriver commands get out of the box its harness runs
commands in?** *(From a measurement, after the questions above.)*
Codex runs every command of an agent in a sandbox that cuts off the network, and that
includes the connection to workriver on the same computer. Example: a Codex worker
finishes and runs `workriver task deliver`; inside the sandbox the command cannot reach
workriver, so nothing is delivered. Claude has no such sandbox unless you turned it on
in your own Claude settings; then the same holds. Three ways:
(a) Leave it to Codex: the agent asks for each workriver command to run outside the
sandbox, and Codex's automatic reviewer says yes or no each time. Nothing is built.
Cost: every report an agent makes waits for a second model's opinion; when it says no,
you get a card to answer within a minute, and if you do not, that report is missing.
(b) Open the sandbox's network. Nothing shows on the page. Cost: every command of the
agent can then send anything anywhere on the network; the sandbox stops guarding that.
(c) Give each agent one tool named "workriver" that carries the same commands to
workriver outside the sandbox, over the connection workriver already has to the agent.
Cost: it is built for each harness; in an agent's output you see "workriver" tool calls
where you saw shell commands; and for a harness that needs it in that form it is the
"MCP" kind of tool, which this project had said it would not use for now.
*Recommended: (c). It is the only one where a report's arrival does not depend on a
reviewer's mood and where the sandbox stays as tight as it is.*


***Answered 2026-12-12: (a) first: Codex's own way out, and one sentence of the guide.
Measured with a real Codex: without the sentence 3 runs of 3 fail; with it 2 of 2 work,
one call of the review's model for the command. (c) is not chosen now and stays a later
way. (b) is not taken.***

**Q9. Can the always-on machine start its record again under the same id?**
No. The user’s choice to report a mismatch without repairing it
(«第二种», 2026-12-16) supersedes «加» on Q9 (2026-12-14). See 3.3.
M1 still checks the table identity. It compares neither the highest
number assigned nor the highest answer saved. A reversal can therefore
go unnoticed at opening. M6 checks the number and the command's own
mark on replay (3.3). A gap or another mark at that number blocks this
machine's queue, including after restart. It gives no evidence for the
general pause in 7.3. There is no action to reset the table.

### Told, not asked

Nothing the user decides; each is said to them once.

- **The connection uses a socket file, not a port** (3.1): only your own account on a
  computer can reach the data service; nothing you see changes.
- **A file you attach is stored on the agent's machine under a name workriver makes**
  (its fingerprint and its ending); the agent is told the name you gave it (section 6).
- **The test machines at the end are opened inside the budget and reported after**, by
  your decision 166; one check needs a command run on your own working machine.
- **N6 becomes one acceptance pass**: nothing is left for it to build (1.1).
- **Decision 159's open point is gone with the streams**: no whole content is replaced
  any more (1.3).
- **The always-on machine needs git** (with Q3).
- **The copies of the code are kept where one line of the configuration says** (5.8); a
  place that is not there stops nothing but the code view.
- **If workriver's own data is older than what a machine has applied, it pauses writes
  of work** (7.3). One line gives the proof and says reading remains possible.
- **On a Mac every write waits for the disk itself** (3.3), so that a loss of power
  cannot look like older data; what it costs is measured.
- **Before the first slice is built, you run one command on your own working machine**
  (section 11): it prints three lines of yes or no.
- **An agent whose own file went back in time is refused, with the reason beside it**;
  you close it and start it again (7.3).
- **A machine cut off for 2 minutes shows under "needs you"** if
  work is waiting there (7.1).
- **A Codex account must be allowed the model of Codex's automatic review**, or no
  workriver command of a Codex agent arrives (3.5).
- **Files kept outside git (LFS) do not cross**: the page shows their pointer text
  (5.5).
- **Two computers' clocks can disagree on the page**: an output row's time beside a
  message's (7.2).
