# next: N5 in detail — several machines

The main document is [README.md](README.md); the architecture is
[services.md](services.md), and where this file and services.md differ, services.md
holds until the user has answered section 14. This file is to N5 what
[sidecar.md](sidecar.md) is to N2: it makes fixed what the other files leave open, and
repeats nothing they settle; it points.

**Status.** A design for confirmation. Nothing here is built. Marks:

- **(decided)**: a decision of the user, with where it is written.
- **(proposed)**: this file's own. Where it brings a mechanism, changes what the user
  sees or touches a decision of the user's, it is a question of section 14 and is not
  decided here.
- **[two-way]**: a name or a number, cheap to change.
- **Qn**: the question of section 14 a statement waits on.

Sections 1 and 2 are the report of what exists. Sections 3 to 12 are the design of what
was open. Section 13 lists the sentences of the other files that change once this is
confirmed. Section 14 has the questions for the user.

## 1. What N5 and N6 are, and what is already settled

### 1.1 The defining sentences

| Where | The sentence |
|---|---|
| README.md:147-149 | "N5: the machine service as its own process and the API between machines ([services.md](services.md) section 11.3, steps 5 to 8). N6: offline (services.md section 9), supersede, split. Each is detailed and reviewed before it starts." |
| services.md:630-632 | "Segment N5 (the connection and the exchange) is replaced by steps 5 to 8. Of N6, offline is section 9; supersede and split stay as they are; changing the page machine and the upgrade between machines go." |
| services.md:567-570 | Step 5: "The machine service as its own process, reached through `/api/v1`: orders and reports, the heartbeat. Of delivery it carries two frames, `give` and `entry`". Step 6: "The output at the data service". Step 7: "An agent's commands through the machine service". Step 8: "Through ssh: a machine joined by the user; the cases of section 9 for real" |
| README.md:1044 | N5's acceptance "will at least cover": "The cases of services.md section 9 for real; three machines; real git for a merge; its performance items, across the API" |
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
| An agent's commands: a row first, kept, applied once in order, one outcome | services.md 7 |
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
| A forwarded port changes at every connection, because a dead session can hold a fixed one for many minutes; a user's own `LocalForward` in the ssh configuration breaks the forward | Section 3 forwards a socket file, which has neither problem |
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
| **C1** | **Code is not a record. It crosses machines by git's own transport and by nothing of workriver's; the API carries only that it moved.** The mirror is held by the always-on machine, so a read of code is answered there (S6) | The user's decisions of 2026-12-10; README's door 30 |
| **C2** | **A position that does not fit the file it counts in is refused, never repaired.** A machine's record that went back in time, or a data service's, is another record under the same name | S8, said of a record that was made again by copying |

**What C1 removes**: the read "a line's diff" that a machine answers (services.md 6.4,
permissions.md O6 for R17), with its "the machine is cut off" for code; `Runner::Ssh` has
no use.

## 3. The link

What it is, who opens it and what travels are services.md 4 and 4.1. Open were the three
points below.

### 3.1 What ssh forwards **(proposed, Q1)**

| Candidate | Cost | |
|---|---|---|
| A. A local TCP port forwarded to the data service's port, as services.md 4.1 words it | A port on `127.0.0.1` is open to every account of that computer, on both ends, and the machine's entry asks for no secret (the id is not one). On a computer other people log in to, any of them is then an administrator of the data, and on the always-on machine any account can run what `workriver account password` runs. Also main's two problems of section 1.4 | Turned down |
| **B. A socket file forwarded to a socket file** (`ssh -L <local path>:<remote path>`, OpenSSH 6.7 and later) | The path limit of 104 bytes. A client that speaks HTTP over a socket file (section 3.4) | **Chosen** |
| C. No forward: a program run over there by ssh per connection, its input and output the byte stream | A process per request on the always-on machine, or HTTP and the WebSocket folded into one stream by code of ours | Turned down |
| D. An ssh library inside workriver | It would have to do again what the user's ssh does: his configuration, his agent, his host keys, the authentication that lasts 20 hours (U24) | Turned down |

With B **the trusted unit is what U9 says it is**: "the account workriver runs under
there". A directory of mode 700 holds it, on both ends, and nothing is added to guard it:
no token for a machine, no check of a peer.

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
  limit.

### 3.2 The ssh child

| | |
|---|---|
| The program | The system's `ssh`, found on `PATH`, with the user's own configuration, keys and host keys. workriver holds no key and accepts no unknown host key |
| Its arguments **[two-way]** | `-N`, the one `-L`, `BatchMode=yes`, `ExitOnForwardFailure=yes`, `StreamLocalBindUnlink=yes`, `ServerAliveInterval=10`, `ServerAliveCountMax=3`, `ControlMaster=yes` with a `ControlPath` in the machine's data directory (section 5.4 uses it) |
| When it exits | That is the event "the link is gone". The machine service starts it again after 1 s, doubling to 30 s, without end (services.md 4.1), and at once when the computer woke from sleep (main's check: the wall clock ran ahead of the steady one) |
| When it runs and nothing answers | The WebSocket's own ping finds it: lost after 30 s of silence (services.md 4.1) |
| An authentication that expired | The child exits and the next one cannot authenticate (`BatchMode` asks nobody). The machine is cut off; after 2 minutes the page says so (services.md section 9, U24). Whether a connection already open outlives the expiry is section 11 item 1 |

The two timers are not two mechanisms for one thing: ssh's finds a network that died
under a living ssh; the WebSocket's finds a data service that hangs.

### 3.3 How the machine is known, and what is checked at the opening

The machine names its id on every request (a header) and on the WebSocket's opening
(M1). The id is no secret (services.md 4). The opening also carries, as services.md 4.1
has it, the identity of this start of the machine service and the starts it could not end;
**and (proposed, C2, Q7) its command table's identity and the `seq` of the last command it
holds an outcome for.** The data service compares that with its own position for the
machine:

| The machine says | The data service has | Then |
|---|---|---|
| A table, any `seq` | No table for this machine | The first opening: the table is recorded |
| The same table, `seq` = the position | — | Go on |
| The same table, `seq` = the position − 1 | — | Go on: the last outcome was lost on the way and is asked again (services.md 7) |
| The same table, `seq` further below the position | — | Refused: **the machine's record is older than what was applied from it** |
| The same table, `seq` above the position | — | Refused: **the data service's record is older than the machine's** |
| Another table | A table | Refused: **this id belongs to another data directory** |

A refused opening binds nothing, changes no row but the reason on the machine's row, and
is tried again like any lost link, so it clears by itself once the cause is gone. The
machine's card says the reason and the way out: remove the machine and join it again as a
new one (services.md 6.5: "A machine joined again is a new machine: a new id and an empty
directory").

Why the last row is not "start over from 0", as a position in an agent's file does
(sidecar.md 3.5): the same file holds the machine's record of its acts, and an order is
acted on once per id only while that record is there (S4). A machine that lost it would
start a sidecar a second time for a start it had already made.

### 3.4 What is bounded, and by what it is spoken

| | Bound | By |
|---|---|---|
| A frame of the WebSocket | 64 MiB, refused above: the connection ends | It is the bound a sidecar's frame already has (sidecar.md 3.1), and these frames travel as they are |
| A page of output | 500 rows or 4 MiB | services.md 8.1 |
| A file | Streamed to disk on both ends; never whole in memory | Section 6 |
| A `give` after `hello` | All of an agent's deliveries that are not ended, in one frame: no bound of its own below 64 MiB. **A stated limit**, the same on one computer | delivery.md section 6 |
| Code | Never on this link | C1 |

Memory on either end therefore does not grow with the total of anything. Section 11
item 5 measures it.

The machine service's client: HTTP/1.1 and the WebSocket over one kind of stream, a
socket file. The WebSocket is `tokio-tungstenite`'s `client_async`, in the lock file
already. For HTTP: `hyper`'s client (its `client` feature brings two small crates, `want`
and `try-lock`; MIT, maintained with hyper) **(proposed)**. Turned down: `ureq`, the
command line's client today, which has no socket files and reads proxies from the
environment; and a client of our own over `httparse`, which the development command
line has for one request and which would here have to do bodies in pieces and
connections kept open.

## 4. Adding and removing a machine

The acts are settled: `machine add` shows an id, the user writes it into that machine's
configuration file, and that is the join (permissions.md W7; services.md section 10);
`machine remove` is one unit (W7a; services.md 6.5). Added here:

| | |
|---|---|
| The join's values **(proposed, Q2)** | Three lines of the machine's configuration file: the always-on machine's ssh address; the path of the data service's socket file there; the machine's id. The page shows the last two ready to copy when the machine is made, and the address is the user's own ssh name for that computer. On the always-on machine and a machine used alone: no address |
| The unit of trust | The account workriver runs under on that computer (U9), and with section 3.1 nothing wider. Joining is the user's act and a grant of everything, in both directions (section 9) |
| What the join does not do | It starts nothing, copies no code and installs nothing. A machine has work when an intent is delegated to it or a manager is placed on it |
| The project's folders on a machine | `<data>/projects/<project id>/` and `<data>/repos/<project id>/` are made by the machine service when it first acts on an order to start an agent of that project. It is what can touch things there (S2); making a folder that exists changes nothing |
| A teamlead's and a worker's machine | Written by the data service from the intent's (data.md section 2), where today the one process writes its own (services.md 11.3, the note under step 4) |
| The same id on two computers (a configuration file copied) | The second to open is refused by section 3.3's last row. Without that check each would end the other's connection at every try, and each change would be read as a machine service started again |
| Removing | services.md 6.5. Added: the mirror keeps that machine's lines as they last arrived; what it fetched (section 6) and its repositories stay on its disk. **Removing serves the machine nothing more; it does not take its ssh login away.** That is the user's, on the always-on machine |
| A manager's machine changed (W2a) | data.md section 2. Built here, with the page's warning where the machine is chosen **(decided 2026-12-10; the words are Q10)** |

## 5. Code

### 5.1 The mirror

| | | |
|---|---|---|
| How many | **One bare repository per `repository` row** | Per project would put unrelated histories into one object store; one for everything the same, with one lock and one repack for all. Per line or per machine would send a repository's whole history once for each |
| Where | On the always-on machine, in a directory beside the two files, as the attachments are (data.md section 1): `mirror/<repository id>.git` **[two-way]** | The id, not the name: nothing a person or an agent wrote is in the path |
| Who makes it | The data service, when it first names it to a machine (5.3): `git init --bare`, and its configuration | The data service holds it and reads it (C1, S6) |
| Its configuration | `receive.fsckObjects=true`: an object that is not well formed is refused. `gc.pruneExpire=never`: no object is ever removed. No hooks | Another machine's bytes are a real boundary; git's own check, one line |
| Its refs | `refs/workriver/lines/<line id>/head`: the line's branch. `refs/workriver/lines/<line id>/base`: what the line's `base` names on that machine | A line's id is the data service's. **A branch's name is an agent's text and is never a ref's name here** |
| Who reads it | The data service, for R17: `views/diff.rs` as built, with the mirror for the place and the two refs for the branch and the base | "One reading is one snapshot" stays: the first page resolves the two refs |
| Who writes it | The machine services, by `git push`, each its own lines' refs. Nothing else | Git locks a ref while it moves |
| On one computer | **The same** (proposed, Q3): the machine service pushes to the mirror by its path. "Nothing is special to local" (services.md section 3). Its cost: each repository's history a second time on that disk | The other way is two code paths for the page's read, and the common one tested less |

README's "workriver runs no git" becomes: **workriver runs git for two things: a machine
service pushes a line's commits into the mirror, and the data service reads the mirror.**
It still clones nothing, fetches nothing, merges nothing and pushes to no remote of the
project: that is the teamlead's (data.md 6.1).

### 5.2 Who pushes, and when

**The machine service, of the machine the line's intent is on.** It can touch the
checkout (S2); what it pushes it reads from git and decides nothing about.

**What to keep mirrored is given to it as a list** (S4): the open lines of its machine
that have a repository, each `{line, project, repository name or local path, branch,
base, the mirror's path}`. The data service sends the list on the WebSocket at every
opening and after every commit that changes it. It is read from the rows each time, and
kept nowhere; the machine holds it in memory. It differs from an order in one thing: what
it asks can be done again without harm (pushing a commit the mirror has changes nothing),
so it needs no row of the machine's record and no "once per id".

**A look** is one `git for-each-ref` in a repository's place, which gives every listed
branch's commit at once, and a `rev-parse` of each `base`. A line whose two commits are
not what the mirror has is pushed. What the mirror has is read from the mirror: one
`git ls-remote` per repository when the list first arrives after an opening, then what
the machine itself pushed. Nothing of it is stored.

**When a look is made (proposed, Q4).** Decision 87 holds here: an event wherever one can
come.

| Candidate | | |
|---|---|---|
| A hook in the working repository | The user turned it down: no hook, the repository unchanged. An agent can also remove it | Turned down |
| A timer | Main's way (15 s). A deadline where an event can come | Turned down |
| Watching the repository's directory | Git keeps refs in three forms (loose files, `packed-refs`, reftable) and worktrees share them, so the watch is of the whole git directory, which changes at every step of an agent's work: as many looks as the next row, plus a watch per directory on Linux | Turned down |
| **An agent there finished a step** | The machine service reads every row of its agents' files already, to send the output (services.md 8.1). **A row that ends a tool call or a turn (`tool` `completed`, `turn` `ended`) of any agent on the machine asks for a look**; so does the arrival of the list. A commit is made by an agent's tool call, so the look comes right after it | **Chosen** |

- One look runs at a time per repository; a request that comes during a look leaves one
  more to make, however many came.
- **A commit made by hand** in a terminal on that machine reaches the page at the next
  such row there, or when the link is next opened. It is the one case with no event.
- A cut-off machine looks at nothing (it could push nothing); the opening's list brings
  the look that catches up.

### 5.3 The push

```text
git -C <the repository's place> push --no-verify --force --atomic <mirror> \
    <head commit>:refs/workriver/lines/<line id>/head \
    <base commit>:refs/workriver/lines/<line id>/base
```

- **Commits, not names, on the left**: resolved first by `git rev-parse --verify
  --end-of-options <text>^{commit}`, for `refs/heads/<branch>` and for the line's `base`.
  A branch or a base is an agent's text: it is never given to a shell, never placed where
  git reads an option, and never becomes a name over there.
- `<mirror>` is the path the list gave; from another machine it is that path at the
  always-on machine's ssh address (`ssh://…`), which the machine has from its own
  configuration.
- `--no-verify`, no remote, no upstream: as decided. The working repository gains nothing
  and loses nothing.
- **What comes of it is an observation** (S3), sent up the WebSocket and written nowhere:
  `{line, head, base}` when the mirror has both, or `{line, why}` with git's last line
  when it could not be done. The data service keeps the latest per line in memory, for
  the bound connection, and tells the page that code changed (a notice of the kind
  `code`). After a restart of either service the opening's look states it again.

### 5.4 By which connection

**The link's own (proposed, by measurement).** The ssh child of section 3.2 is a
`ControlMaster`; the push runs with `GIT_SSH_COMMAND` naming its `ControlPath`. So a push
authenticates nothing by itself and costs no new connection, and one authentication every
20 hours serves both. Its risk is that a large push delays the heartbeat on the shared
connection: section 11 item 2 measures it, and if a ping can be held past the 30 s, the
push gets a connection of its own and nothing else changes.

This is not a second way for the two services to meet (S9): no record crosses by it. It
is git reaching a repository, as it reaches the project's remote.

### 5.5 What does and does not cross

| | |
|---|---|
| **Work not committed** | **Does not cross (proposed, Q5).** The page shows commits. It is what N4's code view does on one computer already: it reads the branch's commit, not the worktree. The other way, a commit of the worktree's state made by the machine service beside the branch and pushed with it, is a new mechanism that writes into the working repository's object store at every look |
| **A branch rewritten** (amend, rebase, reset) | The ref is moved to where the branch is (`--force`): the mirror says what is so, and nothing builds on it. The commits of before stay in the mirror as objects, since nothing is pruned, so a commit a record names (a review's `reviewed_sha`, a piece of evidence, a merge request's candidate) is still read |
| **A commit that never reached the mirror** (made and rewritten between two looks) | The page says of it what it says of any commit it cannot read: "not here" |
| **A merge's resulting commit** | It is on the trunk, which is the line's `base`: it arrives with the base's ref at the look after the merge |
| **A large repository** | The first push of a repository sends its whole history, once for all its lines and machines; a later push sends what is new. Until the first one ends the page says that no code has arrived yet (5.6). Section 11 item 3 measures it on the user's own repositories |
| **A clone that lacks objects** (shallow, partial) | Git refuses or fetches as git does; a refusal is the line's `why` |
| **Files kept outside git** (LFS) | Their pointers cross, as text. Their content does not |
| **A closed or dropped line** | Leaves the list; its two refs stay, so its code is still read |
| **Between working machines** | Not the mirror's: through the project's remote, as today (door 30) |

### 5.6 What the page shows **(proposed, Q6)**

One quiet line at the top of a line's code view, only when it holds:

| When | The line |
|---|---|
| The line's machine is cut off | "desk-mini cut off since 14:02 · the code as it last arrived" |
| The last push could not be done | "newer code has not arrived: " and git's reason |
| No ref of the line is in the mirror yet | "no code has arrived yet" |

The code view never says "the machine is cut off" in place of the code.

### 5.7 Cleaning

**Nothing is removed in this version (proposed, Q8)**, as nothing is anywhere
(services.md 8.2). `gc.pruneExpire=never` keeps what no ref reaches; git's own repack at
a push keeps the number of packs down. The always-on machine's disk holds every
repository's history once and every rewritten commit. The machine's card shows the
mirrors' size beside the output files' (page.md 6.2) **(proposed)**.

## 6. A message's files

**(decided 2026-12-10)** in its direction; the form below is **(proposed)**.

| | |
|---|---|
| What says a message has files | The delivery's `what`, for a message: `files`, each `{id, sha256, name, size}`. An added field of `give` (delivery.md section 6) |
| Who asks for them | **The sidecar**, when it makes the entry: one request per file to its machine service's local listener, with its token. The sidecar's connection has no answers ("no frame has an id and none is answered", sidecar.md 3.1), so this is HTTP, as an agent's command is |
| Who fetches | The machine service: `GET` under `/api/v1/` for that attachment, with the sidecar's token passed on, so the data service authorizes it as that agent reading that message's file (permissions.md R16). The body is streamed to a temporary file, hashed, compared with `sha256`, and renamed into place. A file whose hash differs is not kept and the request fails |
| Where it is kept | `<data>/agents/<agent id>/files/<sha256>.<extension>` **[two-way]**: per agent, so one agent's fetch gives another nothing; the extension from the data service's own table of types (data.md, `attachment.mime`). **The name a person gave the file is never part of a path**; it is told to the agent in the prompt's text, beside the path **(Q9)** |
| When the message is begun | A message's condition (delivery.md section 5) gains: its files are here. The sidecar puts the paths after the message's text |
| The machine is cut off before the files came | The sidecar's connection is closed with the link (services.md 5.3), so the entry stays to do. When the link is back the `give` comes again and the sidecar asks again: "a machine cut off delivers such a message when it reconnects, as any message" |
| The data service refuses the file | The entry ends `not_done`, `cannot_read`, and its sender is told (delivery.md section 9) |
| On one computer | The same path |
| Cleaning | None in this version (Q8) |

An agent's own files going up (a post with files from the command line) are a command
with bytes: the command line gives the bytes to its machine service, which keeps them
under their hash beside the command's row and sends them before the command, by the
hash. It is built only if the cutover's command line posts files at all, which no file
here says.

## 7. Across a cut

Events, reads and deliveries across a cut are settled: services.md 5, 6.3, 7 and 8, and
delivery.md section 8, whose guarantees need nothing from this file. Three points were
not said.

### 7.1 The record of a machine's connection

`machine.heard_at` (data.md 6.1) is the whole record **(proposed)**:

| When | `heard_at` |
|---|---|
| A connection is bound | Emptied |
| The bound connection ends | The data service's time then |
| The data service starts | Every row where it is empty gets the time of the start: those machines were bound when the process ended, and when they were last heard is not known more closely |

So "connected" is "`heard_at` is empty", the page's "cut off since" reads the column, a
change of it is an ordinary write that tells the page (kind `projects`), and no write is
made per heartbeat. Which connection is the bound one stays the process's own knowledge
(services.md 5.1). The 2 minutes to "needs you" are one timer set when the connection
ends or the data service starts.

Everything the page shows from it is listed in page.md (the footer's words, the intent's
row, the middle's title, the machine's card, the line under an agent, the row under
"needs you", the words beside a delivery, the reads a machine answers) and is built in
N5 as it stands there.

### 7.2 Clocks

**No time of one computer is compared with a time of another, and none orders anything**
(door 7). What crosses:

| | Whose clock | Used for |
|---|---|---|
| A launch's deadline | The machine's; only a duration travels (services.md 6.2) | The data service's timer to ask again |
| A card's limit | The sidecar's (sidecar.md 5.5) | Its own timer |
| An output row's `at` | The sidecar's | Shown as it is |
| `heard_at`, a delivery's times, a message's time | The data service's | Shown |

A consequence, stated and not handled: an output row's time and a message's time beside
it on the page can disagree by the difference of the two clocks.

### 7.3 A record that went back in time (C2)

No backup and no restore are in this version (U19). A disk image restored, or a data
directory copied back, can happen all the same; this says what then.

| What went back | With section 3.3's check (Q7) | Without it |
|---|---|---|
| A machine's data directory | Refused at the opening, with the reason, **if a command was applied from it since the copy** | Commands the agents give next take numbers already applied and are answered as applied; they are lost without a word |
| The same, and no command since the copy | Not seen. Then per agent: output and notices up to the position the data service has are not stored again, and an entry the old file has to do is done a second time (delivery.md section 8's known gap, decision 175) | The same |
| The data service's files | Every machine that kept a command since is refused, with the reason. The rest goes on, and what the data service lost of them is sent again from its older positions: notices and output are stored again from the agents' files | A machine's next command is beyond the position; what the data service does with it is not defined |

The check is one comparison and makes the common case loud. It is not a restore, and it
does not claim to see every copy.

## 8. The failures

Each line is what the rules give. "No change" means the file named settles it.

| What happens | What follows | By |
|---|---|---|
| The link is cut in the middle of a turn | The turn goes on; its events are in the agent's file; nothing new reaches the agent. Back: a look, what is owed, kept commands in order, the `give` with everything not ended, output behind all else | services.md 5.3, 6.3; delivery.md section 8 |
| Cut while a page of output, a command or a report is on its way | The request fails or its answer is lost. It is sent again and answered as the first was: the output by its position, the command by its `seq` and the one outcome, the report by the order's id | services.md 5, 7 |
| Cut in the middle of a push | Git moves a ref only after every object is there, and discards what came of a push that did not end. The mirror's refs are as before. The opening's look pushes again | Section 5.2 |
| Cut in the middle of a file | The temporary file is dropped. The `give` after the reconnect has the sidecar ask again | Section 6 |
| The link's ssh child dies | The link is gone: the row above, each for what was under way | Section 3.2 |
| A network that answers nothing (a gateway that dropped the connection) | ssh's own probe ends the child after 30 s; the WebSocket's ping finds the same | Section 3.2 |
| The machine's computer sleeps and wakes | The reconnect is tried at once on waking | Section 3.2 |
| The data service restarts | Every machine is cut off for that long. A push that was running goes on and ends: it does not pass through the data service. Its report is lost and stated again after the opening. `heard_at` by 7.1 | services.md section 9; 5.3; 7.1 |
| The always-on machine restarts | The same, and its own agents are a machine that restarted. A push that was running fails and is made again | services.md section 9 |
| A machine service restarts | services.md 5.3. The list of lines is given again at its opening | No change |
| A machine restarts while cut off | services.md section 9 | No change |
| ssh's authentication expired on a machine | It is cut off; the page says so after 2 minutes. A push fails with it and is made again when the link is back | services.md section 9 (U24) |
| A machine's data directory went back in time | Section 7.3 | C2 |
| The data service's files went back in time | Section 7.3 | C2 |
| The same machine id on two computers | The second is refused, with the reason | Section 3.3 |
| **Two data services on one database** | The second does not start: the lock in the place where the database is | services.md section 10 |
| **Two data services, two databases** | A machine reaches the one its configuration names. At the other its id is unknown and it is refused, "not a machine here". The always-on machine's own id is the one id both can hold (services.md section 10): its machine service then meets a table that is not its own and is refused by section 3.3 | permissions.md M1; section 3.3 |
| A machine and the data service of different versions | They work together through the API (U13). A sidecar's frame of another protocol number is refused at `hello` | services.md 4.1; sidecar.md 3.2 |
| A machine is removed while cut off | Nothing is given to it when it is back; its kept rows stay as they are | services.md 6.5, 7 |
| The always-on machine's disk is full | A unit that cannot commit promises nothing, and the machine sends again (services.md 7). A push is refused by git: the line's `why`. Nothing more is designed | — |
| A machine's disk is full | A command that cannot be written as a row is answered as failed, not as kept | S3 |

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
| Become the user of the page | It can run what `workriver account password` runs |
| Run code on every other machine | By writing a start of an agent there, which that machine's service carries out |
| Put any content into any mirror and any file an agent is given | It can write there |
| Read the code of every project that has a line anywhere | The mirrors are on that disk |

And the other way: **the always-on machine can run anything on every joined machine**,
by the orders that are the product (start an agent with a prompt, end processes).

**An agent is such a compromise away from none of this**: it runs as that account. The
tokens and the permission rows are "a rule for agents that follow the rules, not a guard
against a process of the same account" (runtime.md 4.1), and this file changes nothing
of that.

**What is checked on another machine's bytes all the same**, and why: they can be of
another version, cut short, old, or a mistake of configuration. None of it is a guard
against the list above.

| The check | Against |
|---|---|
| A frame that does not decode ends its connection; a field not known is ignored (services.md section 2) | Another version; a stream cut short |
| What a machine passes on is about its own agents: the agent of a command, an output page or an observation is on that machine, or it is refused (permissions.md 7.2, "its agents") | Two machines' configuration files swapped |
| Section 3.3's comparison at the opening | A record that went back; one id on two computers |
| A frame above 64 MiB is refused; pages and files have their bounds (3.4) | A length that is wrong |
| The mirror refuses an object that is not well formed (5.1) | A damaged repository |
| A fetched file's hash is compared (section 6) | A transfer that went wrong |
| A branch, a base, a file's name: never an option, a shell word or part of a path (5.3, 6) | An agent's text, which is a boundary of its own, on one computer as well |

**What section 3.1 changes**: with a port, any account of a shared computer was inside
this boundary. With a socket file, only the one U9 names.

## 10. What of the merged code changes

Read at the tip N4 left (`adb1282`); no line was counted.

| Where | Change | Slice |
|---|---|---|
| `node.rs`, `main.rs` | One process is the data service and its machine's service together (services.md 11.3, under step 4). It becomes two entries, `serve` and `machine`. `serve` holds no sidecar and no child | L1 |
| `agents/runtime.rs`, the `Runtime` trait | `spawn`, `kill`, `observe`, `processes`, `deadline` and `sweep` return or cause what happens on a machine: each becomes an order and its report (services.md 6.2). `publish`, `hang_up` and `hang_up_all` become frames down the machine's connection. The tests' runtime (the sidecar crate's rig) stays behind the same trait for the data service's own tests | L1 |
| `agents/sidecars/` (connections, files, hand, processes, sweep) | Moves to the machine service whole; it is the machine's half already | L1 |
| `agents/consumer.rs` | Its queue is fed from the machines' WebSockets, in each one's order; a connection's end and a machine service started again are handled as services.md 5.3 has them | L1 |
| `http/sidecar.rs` | `/api/sidecar` is the machine service's route. The token is turned into a principal by a request to the data service before the upgrade | L1 |
| `store/machine.rs` | `machine.sqlite` gains the `command` table (data.md 6.3) | L3 |
| `agents/output.rs`, `store/` | The read opens the agent's file today ("until the output is copied to the data service"). It reads the output file's two tables instead; the machine service's sender is new | L2 |
| `cli/client.rs` | An agent's command goes to its machine's service, which keeps it | L3 |
| `projects/` | A machine's row: `heard_at` by 7.1, the reason of a refused opening; `machine add` and `machine remove` | L4 |
| `views/needs.rs`, `http/needs.rs`, `http/projects.rs`, `views/agent.rs`, and the page | Everything of "cut off", which N4 left out by the user's decision | L4 |
| `views/machine.rs`, `metrics/`, the `raw` read | Answered by this machine only today (`machine.elsewhere`). They become the reads a machine answers (O6) | L4 |
| `views/diff.rs`, `http/diff.rs` | The place is the mirror; the branch and the base are the two refs. The paging and the snapshot stay | L5 |
| `workriver-sidecar` | A message's `files`; the condition "its files are here"; the request to the machine service | L6 |
| `files/` | The route a machine service fetches a file by | L6 |
| The old `server/` and `runtime/` trees | Not N5's: they go at the cutover. `runtime/ssh.rs` is read for section 3.2 and not built on | — |

## 11. To be measured before this is built

Each with what follows either way. None is relied on above.

| # | The measurement | Blocks | If yes | If no |
|---|---|---|---|---|
| 1 | Does the user's real ssh, from a working machine to the always-on one, forward a socket file and act as a `ControlMaster`? Does an open connection outlive the 20-hour expiry? | L7; Q1 is asked now, on OpenSSH's documented behaviour | Section 3 as written | Without socket forwarding: candidate A with a secret for the machine, which is a new mechanism and goes back to the user. An open connection that ends at the expiry changes nothing: it is a machine cut off |
| 2 | On one ssh connection, while a push of about 1 GiB and a backlog of output run: the longest gap between pings, and the p95 of a small request. Through real ssh between two machines | 5.4 | If the gap stays far below 30 s: one connection | The push gets its own connection |
| 3 | The first push of the user's real repositories to a mirror on another machine: time and size. And one more commit: the time from the commit to the mirror's ref | 5.5, 5.6; the wording of Q6 | It sets what "soon" is on the page | — |
| 4 | The cost of a look in a repository with many worktrees and branches, and how many looks an hour of real work of 20 agents asks for | 5.2 | Under a few milliseconds each: as written | The look is asked for by `turn` `ended` only |
| 5 | Peak memory of both services while a day's kept output and commands are sent, and the longest time one page of output holds the output file's writer | 3.4; the user's rule of 2026-11-30 | Reported | The page is made smaller |
| 6 | Can an agent's command reach its machine service's listener under each harness's own sandbox? (Codex's write-restricted mode could not reach `127.0.0.1` in an earlier probe) | L3 | The listener stays | A socket file under a directory the sandbox allows |
| 7 | One request through the forward: p50 and p95, on one computer and between two (it was 13.7 ms p95 for one kept-open hop, in the design of before) | perf.md's across-machines items | Reported | — |

Items 4 and 6 need one computer. Items 1, 2, 3 and 7 need real ssh; 1 needs the user's
own machines, since his authentication is not an ordinary instance's.

## 12. The slices

### 12.1 Each, and how it is tested on one computer

**Every slice is tested on one computer with a data directory per service**: one for the
data service, one for each machine service. A second machine is a second machine service
with its own directory and its own id. Real ssh and a second computer are in no test.

| Slice | Builds | Its tests, on one computer |
|---|---|---|
| **L1** The two processes and the link without ssh (step 5) | `serve` and `machine`; the socket file; the opening (M1) with section 3.3's check; the heartbeat; binding and its end; a machine service started again; a sidecar's frames both ways; the orders O1 to O4 and their reports; looks | Two processes, two directories. Either one killed and started again, at each step of a start, a delivery and a close: the cases R1, R1m and C1 of sidecar.md 14.1.1 across the two. The same order given twice is acted on once. An opening with a table that is older, newer, or another's |
| **L2** The output at the data service (step 6) | The sender; the two tables; the page's read from them | A backlog built while the machine service is stopped, then sent; killed in the middle of a page; a file made again; a row larger than a page; nothing stored twice, nothing missing, in order |
| **L3** An agent's commands (step 7) | The command table; kept; the one outcome; `workriver kept`; the notice of a refusal | Commands given with the data service stopped, then applied in order; the data service killed between the apply and the answer; a command of an agent closed meanwhile |
| **L4** A second machine | `machine add` and `remove`; an intent delegated to another machine runs there; W2a and its warning; the reads a machine answers; `heard_at` and everything of "cut off" on the page; the 2 minutes | A third directory as the second machine. "Cut off" is that machine service stopped, or its connection closed by the test. The page's e2e against the two |
| **L5** The mirror | The list of lines; the look and its trigger; the push; the observation; the page's read from the mirror and its line of 5.6 | Real git, local paths. A commit, an amend, a rebase, a merge into the base; a branch and a base named to look like an option; a push stopped in the middle; a shallow clone; two machines pushing lines of one repository |
| **L6** A message's files | Section 6 | A file fetched once and found again; a hash that differs; the machine service stopped in the middle of a file; a message with files held while its files are not here, and other messages not held by it |
| **L7** ssh, and running it (steps 8 and 9) | The ssh child and its restarts; the configuration file with the join's three values and the two places; the release's systemd units | A stand-in program named `ssh`, first on the tests' `PATH`, that joins the two socket files: its exit, its refusal to start, a forward that answers nothing. No product code knows of it |
| **L8** The acceptance | Nothing | Section 12.2 |

**The order**: L1; then L2 and L3, in either order or together; then L4; then L5 and L6,
in either order or together; then L7; then L8. L1 is the one that cannot be divided
further than its plan finds: the trait and its callers change together.

Step 9 (the units, the configuration file) is not among "steps 5 to 8", but the
acceptance runs on a Linux always-on machine under systemd, so it is in L7
**(proposed)**.

### 12.2 What only two real machines can show

| | Why not on one computer |
|---|---|
| The user's ssh as it is: the forward, the shared connection, the expiry after 20 hours (section 11 item 1) | No stand-in has his authentication |
| A network that loses a connection without closing it; a laptop that sleeps | A process killed is not a network that went silent |
| Latency and throughput: perf.md's items 8, 10, 19, 21, 22, and section 11 items 2, 3, 7 | One computer has no distance |
| Two clocks that differ (section 7.2) | One computer has one |
| A machine service on macOS and a data service on Linux, of two builds | U13's claim, for real |
| systemd starting both services after a restart of the always-on machine | Linux only |
| The cases of services.md section 9, and a real merge by a team on one machine seen from the page on another | N5's acceptance, as README 9.2 words it |

A pair of small instances shows all but the first row; the first needs the user's own
working machine. No real model is needed for any of it but the last row's merge, which a
scripted harness can make.

### 12.3 Open, and whose

| | Whose |
|---|---|
| Whether N6 is an acceptance pass only (section 1.1) | The manager's naming; told to the user |
| The numbers: the heartbeat's, the 2 minutes, the frame's 64 MiB | The manager's first values (services.md section 12) |
| How the two processes are started on a machine used alone that is not Linux | The manager's (services.md section 12). For the tests and the development build: two processes |
| HTTP by `hyper`'s client (3.4) | The designer's, for the review |
| Whether a project may have no repository, and what a line is there | To be verified first (the decision log); section 5 lists only lines that have one |

## 13. What changes in the other files once this is confirmed

Nothing is edited before the user has answered. Then, each in its own file:

| File | Becomes |
|---|---|
| services.md 4, 4.1, section 10 | The data service's `/api/v1/` listener and the forward are socket files (3.1); the join's three values (section 4) |
| services.md 4.1; permissions.md M1 | The opening also carries the command table and its `seq`, with section 3.3's table |
| services.md 5.1; data.md `machine` | `heard_at` by 7.1; the reason of a refused opening |
| services.md 6.4; permissions.md R17, O6; page.md 14.1 and 21.2 rule 4 | A line's diff is read by the data service from the mirror |
| permissions.md 7.2 | The list of lines given to a machine; the observation of a push; the fetch of a file |
| README section 1, section 4, door 30; data.md 6.1 | "workriver runs no git" by 5.1's sentence |
| data.md section 1, 6.3 | The mirrors' directory beside the two files; an agent's files on its machine |
| delivery.md sections 5, 6; sidecar.md 3.4 | A message's `files` and its condition |
| page.md 5.2, 6.2 | The line of 5.6; the mirrors' size on the machine's card |
| README 9.2 | N6 by section 1.1, if confirmed |

## 14. The questions for the user

Each stands alone. The order is by how much work waits on the answer.

**Q1. Should only your own account on a computer be able to reach workriver's data
service, and not other people who log in to the same computer?**
Today's text has the working machine open a local network port that leads to the data
service. Any account on that computer can connect to a local port, and a machine needs no
password there. Example: on a shared development server, a colleague's account could
connect to that port and read or change everything in workriver. The other way is a
socket file inside a folder only your account can open; ssh can forward such a file just
as it forwards a port.
*Recommended: the socket file.* Nothing else changes for you.

**Q2. To join a machine, is it right that you paste three lines into its configuration
file?**
Example: on the page you press "+ machine" and name it "desk-mini". The page shows two
lines to copy (the machine's id, and where the data service's file is on the always-on
machine). On desk-mini you paste them into workriver's configuration file and add a
third, the name you use to ssh to the always-on machine. There is no join command.
*Recommended: yes.* It is what the architecture document proposed with two lines; the
third comes from Q1.

**Q3. When everything runs on one computer, should the code still be copied into
workriver's own repository before the page shows it?**
Example: workriver and its agents all on your Mac, a repository of 1.2 GB. With "yes",
workriver keeps a second copy of its history, so about 1.2 GB more disk, and the page
reads code the same way as with several machines. With "no", the page reads the working
folder directly on one computer and the copy on several: two ways, and the one you use
alone is not the one tested most.
*Recommended: yes, always through the copy.*

**Q4. Is it right that new commits reach the page when an agent on that machine finishes
a step, and not on a timer?**
An agent makes a commit by running a command, so the page has it right after. The one
case that waits: you commit by hand in a terminal on that machine while no agent there is
doing anything. Example: you fix a typo and commit at 14:00, and the agents are idle
until 14:20: the page shows your commit at 14:20, or earlier if the connection is opened
again. The other way is to check every few seconds, always, on every machine.
*Recommended: when an agent finishes a step.*

**Q5. Is it right that the page shows only committed code?**
Example: an agent has changed three files and has not committed. The code view shows
nothing of them until it commits. This is already so on one computer. Showing changes
that are not committed would have workriver make a hidden commit of the working folder
again and again.
*Recommended: only committed code.*

**Q6. When the code on the page may be old, should the code view say so in one line, and
still show what it has?**
Three cases, each one line above the code: "desk-mini cut off since 14:02 · the code as
it last arrived"; "newer code has not arrived: " with git's reason; "no code has arrived
yet" (the first copy of a large repository can take minutes).
*Recommended: yes, these three.*

**Q7. If a machine's workriver folder is put back from an older copy, should workriver
refuse that machine and tell you, instead of going on?**
Example: desk-mini's disk is restored from last week's image. Its record of what its
agents wrote is now a week older than what the data service already applied. Without a
check, what the agents write next can be taken for things already recorded, and is lost
without any sign. With it, desk-mini's card says "this machine's record is older than
what was applied from it" and how to get out: remove the machine and join it again as a
new one. The same check tells you when two computers were given the same machine id, and
when the data service's own files were put back. It does not notice every such copy,
only the ones where something was written in between.
*Recommended: refuse and say why.*

**Q8. Is it right that workriver's copies of the code, and the files it fetched for
agents, are never deleted in this version?**
Example: after a year the always-on machine holds each repository's history once, plus
every commit that was later rewritten; each working machine holds every file its agents
were sent. Nothing else is deleted in this version either. The machine's card would show
the size.
*Recommended: yes, and show the size.*

**Q9. A file you attach is given to the agent under a name workriver makes; is that
right?**
Example: you attach "设计 草图 v2.png". On the agent's machine it is stored as its
fingerprint with the ending ".png", and the message tells the agent: the file "设计 草图
v2.png" is at that path. A name typed by a person can hold characters that are dangerous
in a path; this way no such name is ever a path.
*Recommended: yes.*

**Q10. Where you change a manager's machine, is this warning right?**
"The manager will start on desk-mini with a new conversation. It keeps its place and its
tasks and does not remember what was said." Shown where the machine is chosen, before
you confirm.
*Recommended: yes.*

**Q11. For the test on real machines at the end, may the manager start two small cloud
machines without asking first, inside the budget you set?**
Two notes of yours differ: one says to start them directly within the budget and report
after, a later one says to tell you before starting any. Example: two small instances
for one afternoon, about one dollar, destroyed and checked the same day. One part cannot
be tested there at all: your working machine's sign-in that lasts 20 hours. For that the
manager would ask you to run one command on your own machine.
*Recommended: directly within the budget, reported after; and you run the one check on
your own machine when asked.*
