# next: one database behind one data service

**Status: a design for confirmation.** It replaces "a database on every machine, joined by
sync" ([data.md](data.md) sections 1, 2 and 5, [sync.md](sync.md) whole) with one database
on one machine that is always on. Nothing else is rewritten here: section 12 lists what
each other file must change, and until those files are changed this one holds where they
differ. The main document is [README.md](README.md).

**Why.** Two blind reviews of the design's complexity named the replication between
machines (streams and packets, the page machine number, a channel ordered by another
machine) as the largest cost of the rewrite. Section 11 has what it costs, measured.

**Whose each part is.** Three marks are used throughout:

- **(user)**: the user's decisions of 2026-12-06, quoted in section 1 (U1 to U10).
- **(manager a to i)**: the manager's additions, not confirmed by the user. Section 10
  judges each.
- **(designer)**: what this file adds beyond both. Every such place is marked, and section
  16 asks the user about each one that changes what the user sees.

Not designed again, and no decisive fact was found against the choice: each machine keeping
its own data with the page joining them; a shared network database that every machine's
daemon writes directly.

**A standing rule of the user (2026-12-06)**: «以后不需要追加防自己内部代码的 过度防御». No
defence is added whose only adversary is another module of this codebase; what is built of
that kind stays. This file was read against it: one thing of the designer's was such a
defence and is dropped (section 14, door 6). What remains guards against something
outside the code: a network that drops or doubles a connection (5.4), a store that fails
(7), the user's own mistake (the installation), an agent's shell (4.1).

**Revision 2** answers the design review of revision 1 (21 findings, all accepted) and
takes in two more decisions of the user (U9, U10). What it changed is marked **[r2]**
where it stands. Most findings were one of four things, and each is answered by a rule of
section 2 rather than by a row of its own:

| What was wrong or missing | The rule | Where it now stands |
|---|---|---|
| A number was used without the identity of what it counts in: an output row and a reader's position across a file made again; a frame, an answer and a drop across two connections of one machine | **S8, new** | 4.2, 5.1, 5.4, 8.1; door 5 |
| S3 put three different things under one word: an event replayed by position, a snapshot of now, an observation that can be made again. And being cut off was written as if it changed a delivery's state | **S3 and S5, rewritten** | 5.2, 6.4 |
| A restore was treated as a restart | **S9** (rewritten in revision 3) | 9.4 |
| A kept command had no stated end | **S4, as it was**: the outcome of a command is something the data service wants done on a machine. No new rule | 7 |
| The designer contradicted a standing decision or left one open: a close of a `starting` generation (decision 86, W29); the launch deadline of a cut-off start; the reader's bounds for a large row; what a machine can promise about a harness; the scope of delivery.md's change; the order of the steps | No rule: the existing documents already decided these, and revision 1 read them wrongly | 6.2, 6.4, 7, 8.1, 12, 13 |
| An ssh login on the always-on machine is a terminal there | **The user's decision U9** | 4, 4.1 |

**Revision 3** answers the second review (12 findings, all accepted). Six were all of
section 9.4: revision 2 had answered the first round's restore findings with machinery
(an era, a reconciling of deliveries against action records, commands replayed), and
each piece had further cases. The manager proposed a simpler base rule, **a restore
resumes nothing**, and asked for an honest judgement. It holds, and it is adopted
(S9; section 9.4): no decisive reason against it was found, and the one that looked
like one, moving the always-on machine on purpose, is not a restore at all. The era, the
inventory, the reconciling and every replay across a restore are **removed**, not
reworked. The other six findings are answered where they stand. Changes are marked
**[r3]**.

**Revision 4** answers the third review (7 findings, all accepted; five on the restore).
Revision 3 said "a restore resumes nothing" and then carried it out as a list of things
the restore command ends; the review found what the list forgot (an accepted sweep, an
outcome owed, a start intended with no agent row yet, a role's message waiting). A list
will always forget one. The rule is now stated at the one place everything owed passes:
**an order is given only on a bound link, and a link binds only to an `active` machine**.
That gate was already in the design (section 5.1); no second one is added. A restore
makes every machine `removed`, and section 6.5 says once what removing a machine does.
The manager suggested a gate per project ("until the user starts that project again");
the machine is used instead because it exists, every dispatch already reads it, and the
user's act of joining a machine again is the start. Changes are marked **[r4]**.

**Revision 5** answers the fourth review (4 findings, all in sections 6.5 and 9.4): an
online removal ends the bound link; removal ends intended starts as failed starts, so
joining a machine starts nothing (this corrects revision 4's sentence just above: the
join opens the gate, the user's start-again starts); a role's message tried and not made
goes back like an untried one; a planned move needs local repositories moved too. Marked
**[r5]**.


## 1. The user's decisions


| # | The user | What it decides |
|---|---|---|
| U1 | «要做的是页面机器和数据库解绑»; «除非不放页面机器，放到远程的永远在线的机器，数据库不和页面机器绑定» | The database is not on the page machine. It is on one machine that is always on |
| U2 | «页面服务 提供api 单一 / 数据服务提供单一的数据库交互 单一 / 机器服务 提供和sidecar的交互以及和数据服务的交互 每台机器都有 / 应用程序提供ui 和页面服务交互» | Four parts: one page service (the API), one data service (the only thing that touches the database), a machine service on every machine (the sidecars, and the data service), the application (the UI, which talks to the page service) |
| U3 | «团队机器检测到连不上的时候先临时存在本地呢？» | A machine that cannot reach the data service keeps things locally and sends them when it is back |
| U4 | Of an agent's output fetched from its machine through the data service: «会增加延迟，且 全责不清晰» | The output belongs to the data service. The machine service only sends it |
| U5 | «2个文件» | Two SQLite files at the data service: the main data, and the agents' output as one table whose rows name their agent. Not one file per agent there |
| U7 | «我的意思是不需要现在的token了，直接和web的账号密码登录 不是都交给库做了？», confirmed «可以» | The user signs in to the page with an account and a password, through a ready-made library. The user's standing token, the one-time code of `workriver open`, the instance challenge, sessions that end with the daemon instance and the client's own re-sign-in go. Agents' and machines' tokens stay. **[r3]** That every action only the user may take is then on the page, and no command line is the user, is not in these words: the manager asked it in the same message («只有用户能做的操作放在页面上») and the user's «可以» answered that message. It is marked as asked and confirmed with U7, and question 16 asks it by itself. Section 4.1 |
| U8 | «有上限不分页， 聊天 agent输出分页» | A list with a natural bound (intents, tasks, agents, to-dos, merges) is returned whole. Only chat and an agent's output are read in pages. Section 4.2 |
| U9 **[r2]** | «承认每台加入的机器都被当作数据的管理员来信任。» | Every joined machine is trusted as an administrator of the data. The ssh login a machine's link uses is an ordinary one and is not restricted. Sections 4 and 4.1 |
| U10 **[r2]** | «删掉», of what was built and is not offered | The merge queue (queue, turn, send back) and resending are deleted, code and tables. It replaces the keeping in decisions 74 and 113. Sections 11 to 13 |
| U6 | «真正需要独立出去的是数据库，不是数据服务？»; «为什么不直接docker拉一个posgresql» | **Open.** The user asked both and neither confirmed nor refused the manager's answer (SQLite now, PostgreSQL when there are several users or the cloud). Section 15 says what PostgreSQL would change here. Decisions 67 and 70 stand: storage is behind ports |

## 2. The base rules

Nine rules. Each says what a part is or what can be known, not what to do in a situation.
Sections 3 to 9 are derived from them, and each table row names the rule it is an instance
of. Section 9.5 says what does not follow.

| # | Base rule | From |
|---|---|---|
| **S1** | **One data service holds every record and runs every rule.** It alone opens the two files. Authorization, what a command may do, who gets a message, every state of a delivery, every reaction: there and nowhere else | U1, U2, U5; manager a |
| **S2** | **A machine service is what can touch things on its machine, and holds no record of the product.** It starts and ends processes, holds the sidecars' connections, reads the agents' files and the checkouts. It decides nothing: it authorizes nobody and keeps no state of a task, a message or a delivery | U2. [delivery.md](delivery.md) B5 already says an attempt is made "by whatever can touch the object" (delivery.md:57) |
| **S3** **[r2]** | **What a machine tells is one of three things, and each travels its own way.** **An event** cannot be read again: it is a row of a file on that machine before it is sent, it is sent in the file's order, and the data service keeps how far it has applied that file, written in the unit that applies it, and says where to go on from. **A snapshot** says how things are now: it belongs to the connection it came on, the next one replaces it, and it is never replayed. **An observation** can be made again: it is written nowhere and is asked for again | U3. All three are the sidecar's, unchanged: a notice "is an event row of the sidecar's file first" (sidecar.md:579-580) and is replayed by position (sidecar.md 3.5); "`hello` is a snapshot and replay is history" (sidecar.md 3.5); a look at a process has three answers and is made again (runtime.md 12.2). Revision 1 named only the first |
| **S4** | **What the data service wants done on a machine waits as rows of the database. It is given on a bound link only, after its commit; the machine acts once per action id and reports what came of it** | delivery.md B4 and B5 (delivery.md:56-57): an attempt is recorded before it is made; what waits is "in the keeper's database and nowhere else" (delivery.md:106-107) |
| **S5** **[r2] [r3]** | **A machine that is cut off is one about which nothing new is known, and to which nothing can be given. On that machine, the data service is a service that is not there.** Nothing takes effect locally. **A link's end records one thing only: the bindings it carried are gone.** No other row changes; that the machine cannot be reached is a fact about the machine, shown beside its agents and written into none of them (section 6.4) | manager d. Liveness has three answers and a lost connection is never "dead" (sidecar.md:512; runtime.md 12.2). A death "is no evidence" about a delivery (delivery.md rows 10, 19) |
| **S6** | **A read is answered by whoever holds what is read.** Records and output: the data service. What exists only on a machine (a checkout's diff, a harness's frame as received, its processes, its load): that machine, through its link, and not at all while it is cut off | U4 |
| **S7** | **The page service holds no record.** It turns a request of the application into calls of the data service and tells the application what changed. Any number of applications may be open | U2; manager h |
| **S8** **[r2]** | **Whatever can be made again has an identity made with it, and what refers to it names that identity. A number counts only beside the identity it counts in.** An agent's file, a connection, a generation, and the data itself (an installation, S9) can each be made again | It is already the rule for a file ("A position is a position in one file of one generation", sidecar.md 3.5) and for a sidecar's connection ("A connection's identity is never reused in the life of the daemon", runtime.md 12.1). Revision 1 did not carry it to the output's rows, to the link, or to restored data |
| **S9** **[r3] [r4]** | **A restore resumes nothing.** Restored data is a new installation, and every machine in it is a machine that was removed: nothing is given to any of them, whatever is recorded as owed, until the user joins it again | The manager's proposal after the second review, adopted; made one statement after the third. By S8 the restored data is another thing, so the question of what to match does not arise; by S4 nothing is given but on a bound link, so nothing recorded from before can be sent by being forgotten in a list |

**What S1 removes, in one sentence.** Every row has one writer, so "who may write this
row" is no longer a property of the row: `owner`, the two kinds of stream, packets, the
whole content, the page machine and its number, the side that keeps a delivery, a channel's
ordering machine and the predicate "project state is current" have nothing left to say.

## 3. The parts

```mermaid
flowchart TB
  app1["Application: a browser or the client"] -- "HTTP + change stream" --> page
  app2[Another application] --> page

  subgraph on[The always-on machine]
    direction TB
    subgraph proc[One process]
      direction TB
      page["Page service: the API"] --> data["Data service: every rule"]
      data --> main[(main.sqlite)]
      data --> out[(output.sqlite)]
      msA[Machine service of this machine]
    end
    msA -- "in-process link" --> data
    scA[Sidecar] == "WebSocket" ==> msA
    scA -- pipe --> agA[Agent]
    agA -. "workriver commands" .-> msA
  end

  subgraph b[Machine B]
    direction TB
    msB[Machine service] --> jB[("machine.sqlite: its own acts, the commands it keeps")]
    scB[Sidecar] == "WebSocket" ==> msB
    scB --> fB[("the agent's file")]
    scB -- pipe --> agB[Agent]
    agB -. "workriver commands" .-> msB
    msB -. "reads" .-> fB
  end

  msB == "the link: one connection B opens and keeps open" ==> data
```

| Part | How many | Owns | Does not own |
|---|---|---|---|
| **Data service** | One | The two files, and the attachments' bytes beside them **(designer, section 8.4)**. Every table of [data.md](data.md) section 6. Every rule: `access`, `projects`, `work`, `merges`, `inputs`, `delivery`, chat, and the half of `agents` that writes rows (the one queue, the one consumer, the dispatch) | A process on any machine; a socket to a sidecar; a file of an agent |
| **Page service** | One | The listener the application reaches; **sign-in** (U7, section 4.1); the change stream's subscribers; the static files | Any record. The account and the sessions are rows of the main file, written through the data service |
| **Machine service** | One per machine that runs agents | The sidecar children and their connections; each agent's directory; `machine.sqlite` (the record of its own acts, which exists, and the commands it keeps, which is new); the checkouts' places; the listener on `127.0.0.1` that agents' commands and sidecars reach | Any table of data.md section 6. It reads none and writes none |
| **Sidecar** | One per generation | As now ([sidecar.md](sidecar.md)): the harness, the agent's file | — |
| **Application** | Any number | A window | Data, and any rule ([client.md](client.md) section 1) |

- **The always-on machine** is the machine the data service runs on. "Page machine" stops
  being a term (manager g): nothing is decided by which computer shows the page.
- **The page service and the data service are two modules of one process** (manager c).
  The boundary exists in the code already: "A route handler does three things: takes the
  parameters, calls one module function, turns the result into an answer" (code.md:242-243),
  and the page gets its data only through `/api` (decision 141). A process of its own for
  either would need a wire for every outward function of every owner; nothing asks for it
  now.
- **One machine alone is the same program with the three services in one process.** The
  machine service's link is then a channel inside the process and carries the same frames
  in the same order; the files, the positions and the action ids are the same. There is no
  second code path for "local" **(designer)**. The always-on machine runs its own machine
  service this way when agents run on it.
- **The machine service is to the data service what a sidecar is to its daemon**: it
  connects, it reports from a file by a position, it is given work after the commit and
  acts once per id. Sections 5 and 6 are that sentence spelled out; no second protocol is
  designed.

## 4. Every connection

| Connection | Who opens it | What travels | How it is authenticated | When it drops | When it returns |
|---|---|---|---|---|---|
| Application → page service | The application | Requests and the change stream, as [page.md](page.md) 21.2 | The account and its password give a session (U7; section 4.1). From another computer: an ssh forward of the port, as now (page.md:1774). The page service still listens on `127.0.0.1` only | The page shows "not reachable" and tries again. Nothing is lost: the application holds nothing | It reads again what it shows. Its session is still good: sessions are stored (section 4.1) |
| Page service → data service | — | Function calls in one process | The page service passes the caller's token; the data service's entry turns it into a principal, in that one place (runtime.md 4.1) | Cannot, in one process | — |
| Machine service → data service (**the link**) | **The machine service (designer)**, as a sidecar connects to its daemon and not the other way (runtime.md:37). One connection, kept open: an `ssh <the always-on machine> workriver link` child joined to the data service's listener, as [sync.md](sync.md) section 2 planned in the other direction (sync.md:31-36). On the always-on machine itself: a channel in the process | Section 5 (up) and section 6 (down) | **[r2] (user, U9)** Being able to ssh into the always-on machine, by an ordinary login, as between machines today ("No secret is exchanged between machines", runtime.md:181-182). The link's `hello` names the machine; the data service binds the link to a `machine` row the user made (`active`), and to the installation both sides remember (section 5.1). What arrives over a link is an agent's or a sidecar's request with its own token; the user has none (U7), so nothing there is the user's and nothing is checked for it | **[r2]** S5, and only when the link that ends is the one bound now (section 5.4). The data service ends every binding of that machine: what that records is section 6.4's one table. The machine service closes its sidecars' connections and refuses new ones (section 5.3) | The machine opens it again with back-off. `hello`, then the positions, then the rest of section 5.2 |
| Sidecar → machine service | The sidecar | The frames of sidecar.md section 3, **not one changed** | Unchanged for the sidecar: `GET /api/sidecar` with its bearer token (sidecar.md:496-501, a one-way door, kept). The machine service cannot read `token`: it passes the token up the link and upgrades only when the data service accepts it | The sidecar tries again, 250 ms doubling to 5 s (sidecar.md:515). Its harness runs on; its file records | `hello`, `owed`, `events {after}`: sidecar.md 3.5, unchanged |
| Agent's command line → machine service | The command | The local API's requests | Unchanged for the agent: `WORKRIVER_TOKEN`. The machine service passes it up; the data service's entry decides | Section 7 | — |
| The user's command line | — | **Nothing of the product's (U7).** With the standing token gone, no command acts as the user: every action only the user may take is taken on the page, signed in. What is left to a terminal is running the machine itself (section 4.1's last table) | — | — | — |

**Who opens the link is a choice (designer), not a consequence.** The machine opens it
because machines come and go and the always-on machine is the one that must be reachable:
a laptop behind a home router can open a connection out and cannot be opened into. The
price: every machine needs an ssh login on the always-on machine. If the always-on machine
is the one that cannot be opened into (a home computer, with team machines elsewhere), the
link has to be opened from its side, as revision 3 had it. The frames are the same either
way; question 3 asks which holds for the user's machines.

**Whom the data trusts [r2] (user, U9).** An ssh login on the always-on machine is a
terminal there: whoever has it can read and write the two files, run any command of
section 4.1's last table, and say it is any machine. Revision 1 claimed that other
machines could not reach those commands; that was wrong, and the user decided it rather
than have the login restricted: **every joined machine is trusted as an administrator of
the data.** What follows, stated once and relied on nowhere else:

- A joined machine means the account workriver runs under there, and so every process of
  that account, its agents included. Nothing in this design stops such a process from
  opening a shell on the always-on machine with that account's key. Joining a machine is
  therefore the user's act and a grant of everything.
- The link's `hello` names its machine and is believed. Machines are told apart so that
  each is given its own work, not so that one is guarded against another.
- What still holds inside one machine is what held before: an agent's token says which
  agent it is, and the entry authorizes it as that agent (runtime.md 4.1). That is a rule
  for agents that follow the rules, "not a guard against a process of the same account"
  (runtime.md:173-174), and now not against a process of any joined machine either.
- The one thing kept apart from all of it is the page: it is reached with the password
  (section 4.1), and a reset of the password cannot stay unseen.

### 4.1 Sign-in (U7)

**The user is whoever holds a session of the page; a session is got with the account's
password and no other way.** The user has no token.

| | Is |
|---|---|
| Where sign-in lives | **The page service.** It serves the sign-in form, checks the password and gives the session, through a ready-made library. It is the authentication layer and touches no domain object, as before (permissions.md rule 10) |
| The library | **Not chosen here: OPEN 10.** The manager's candidates (`axum-login`, `tower-sessions`, `password-auth`) have not been checked for licence and maintenance (decisions 72 and 73 set the test). What the design needs of one: a password stored only as a salted hash made by the library; a session store workriver can put behind a port; nothing of its own on disk |
| Where the account is stored | One row of the main file: the account's name and the password's hash. One user, so one row |
| Where sessions are stored | A table of the main file, behind a port of its own, written through the data service (S1, S7). **A session ends by signing out, by its age, or by a change of the password; never by a restart of the service.** So an upgrade of the always-on machine signs nobody out, and section 9.3 loses that cost |
| How the browser carries the session | The library's way. **If that is a cookie**, the two checks page.md dropped with the cookie come back (page.md:1777-1780: the `Origin` of a write, the cookie's flags), and the `Host` rule stays. To be settled with the library, in page.md 21.2 rule 2 |
| The client | A window that loads the page and shows its sign-in form, like a browser. It runs no command to sign in and watches no navigation to sign in again |

**What goes**, all of it from page.md 21.2 rule 2 and client.md section 3: the standing
token and its file; `workriver open` and its one-time code; the instance secret and the
proof a listener gives before it is sent a credential; the hand-written HTTP exchange that
asks for that proof; the sessions ended at every start; `WORKRIVER_USER` as what makes a
command line the user's; the client's sign-in by itself and the watching of navigations it
needs. **What stays**: an agent's token and a sidecar's (runtime.md 4.1), and how a machine
is known to the data service (section 4).

**Everything only the user may do is done on the page** (the "user" rows of
[permissions.md](permissions.md) section 3: W1 and on). No command line carries the user,
on any machine. An agent's command line is unchanged. **[r3]** This is wider than the
user's words on sign-in: it was asked together with U7 and confirmed with it (section 1),
and question 16 asks it alone.


**What a terminal on the always-on machine still does**, and how each is kept from an
agent. None of these is an action of the product: each runs or repairs the machine.

| Command | Does | Guard |
|---|---|---|
| Start and stop the service; `workriver backup`; `workriver restore` (section 9.4) | Runs the machine | Refused when the caller's environment holds an agent's token or an agent's marker. `workriver link` is started by ssh from another machine and has no such check: a link is trusted by U9 |
| **`workriver account password`**: set the password the first time, and reset it | Writes the account's row. It asks for the password on the terminal it was started from, twice; it takes none as an argument, from a pipe or from the environment. **A reset ends every session**, and the page shows, to whoever signs in next, when the password was last set and that it was set from a terminal | The same refusal. And: no route of either service sets a first password or resets one. On the page a signed-in user changes the password by giving the present one |

**How far that guard goes [r2] (user, U9).** An agent's token is in its environment, and
the marker `WORKRIVER_AGENT` reaches everything its harness starts, detached children
included (measured: runtime.md:204-205). So an agent on the always-on machine that runs
the command, as an agent that follows its instructions would, is refused. **It stops
nothing else**: a process of that account that clears its own environment, one that
writes the file directly, and any process of any joined machine, which reaches the
always-on machine by ssh with an environment of its own (section 4, U9). No rule inside
one account can, and the user's decisions (2026-11-30, and U9) are not to defend past
that. What the design gives instead is that a reset cannot stay unseen: it ends every
session, and the next sign-in shows when the password was last set and that it was set
from a terminal.


### 4.2 Lists (U8)

| A list | Is read |
|---|---|
| Intents, to-dos, lines, tasks, findings, agents, merge requests, machines: each within its project or its intent | **Whole, in one read view.** perf.md's largest: 1,500 tasks and 4,000 findings in one intent, 200 live agents (perf.md:38-39) |
| A channel or a thread; an agent's output | **In pages**: chat by `pos`, 50 at a time (perf.md section 3 item 1); output by `seq`, at most 500 rows or 4 MiB (sidecar.md:2703-2704) |

- **[r2]** A position of a paged read names what it counts in (S8). Chat: `pos`, which
  with one writer (S1) only grows and is never replaced, so it needs no epoch. Output: the
  file and the `seq` in it (section 8.1), since a file can be made again and its `seq`
  then starts over.
- **What goes with the paging of bounded lists** is the manager's reading of U8, not the
  user's words: the signed positions and their key made at each start, `ranked_no`, the
  epoch of a reading, and [code.md](code.md) 4.6's rule that every list is paged
  (code.md:605-607). Whether a paged read's position is still signed is for page.md's
  revision; nothing here needs it.


## 5. The link, upward: files and positions

### 5.1 What the data service remembers

Per installation, in `meta` of the main file **(designer)**: `installation`, 128 random
bits, made when the file is made **and made anew by every restore [r3]** (S9). A machine
stores it when the user joins it and afterwards opens a link only to that installation;
the data service refuses a machine that names another. It guards the user's mistakes: a
machine pointed at the wrong data, and data that was replaced coming back. **Everything a
machine keeps for workriver is kept under the installation it joined** (S8): its
`machine.sqlite`, its command table, its agents' directories; a machine that is joined
again after being removed starts a fresh set (section 6.5). It is the whole of what
replaces the page machine number.


Per machine:

| What | Where | Rule |
|---|---|---|
| The machine: id, name, `active` or `removed` | `machine`, as now (data.md:339) | Made by the user's act; a link binds only to an `active` one |
| Its version, and when it was last heard | `machine` **(designer: two columns)** | Written at `hello`, and at the link's end. For the page |
| **How far its kept commands are applied**: the command table's identity and a `seq` | A local table, one row per machine **(designer)** | S3, S8. Moved in the unit that applies the command. A table with another identity is at its start |
| **[r2]** The outcomes of commands the machine has not yet stored; a count for a command whose unit keeps failing | Two local tables **(designer)**: by machine, table and `seq` | S4; section 7 |
| **Per agent, how far its sidecar's notices are applied**: generation, file, `seq` | `agent_position`, as now, **with one row per agent**: its column `stream` goes, since there is one database and a notice is one unit (it was "one position per stream it writes", sidecar.md:657-666) | S3; sidecar.md 3.5 |
| **[r2] Per agent and file, how far its output is stored**: the file's identity, the order of that file among the agent's files, a `seq`, and how many bytes of the next row are stored | The output file, beside the rows it guards | S3, S8. Two positions on one file of an agent because a position commits with what it guards, and the two files are two transactions |
| What is owed to the machine | No table: read from the rows each time (section 6) | S4 |

Which link of a machine is bound is not stored: it is the process's own knowledge, as a sidecar's
binding is.

### 5.2 What goes up, and from which file

**[r2]** By S3's three kinds. Revision 1 listed `hello` and `take` as rows replayed by
position; neither is: "`hello` is a snapshot" (sidecar.md 3.5), and a `take` has no `seq`
and states the sidecar's situation at that moment (delivery.md row 7).

| What the machine tells | Kind | Where it is first | How "not twice" is held |
|---|---|---|---|
| A sidecar's notices | Event | The agent's file, written by the sidecar | `agent_position`, and the sidecar's own cursor. The machine service carries the frames and reads none of them but `head` (section 8) |
| The output: every event row of an agent's file, without `raw` | Event | The same file | The output's position |
| What a dead generation's file holds: its notices above the position, and its action record | Event | The same file, read by the machine service when the generation is known dead (today the daemon's read, runtime.md 12.8 `notices` and `evidence`) | The same position; the read is repeatable, since the file is never deleted |
| What came of the machine's own acts: a launch, a sweep, the close of a dead generation | Event | `machine.sqlite`'s `action` table, which exists (sidecar.md:873-877): the mark before the act, the outcome beside it | By action id: asked again, it is answered from the record (inputs.md:123-128) |
| An agent's command | Event | `machine.sqlite`, a new table **(designer)** (section 7) | The commands' position |
| A sidecar's `hello` and `take`; the link's `hello`; the heads of the files | Snapshot | Nowhere. It is of the connection it came on | Never replayed. One that arrives on a connection that is not the bound one is dropped (section 5.4). A `take` is answered once, on the connection that sent it, or not at all |
| A generation looked at; the harnesses found; a child's exit; a launch's time left | Observation | Nowhere. It is read from the machine each time it is asked | Nothing to hold: reporting it twice changes nothing (runtime.md 12.3's conditions) |


**One rule decides between event and observation (designer): what cannot be read again
is a row first; what can, is not.** A command's caller is gone once it returns, and an
act's outcome exists only where it was made; a process can be looked at again.

A link's life, in order:

1. `hello` both ways: the link's version, the application's version, the machine's id, the
   installation. A link whose versions differ is refused with the reason and the machine
   stays cut off (section 14, door 3; question 13).
2. The machine sends the head of its command table and of each agent's file. The data
   service answers with its positions for those that are behind.
3. **[r3]** The data service asks the machine to look at every agent of that machine its
   rows do not show closed or dead: today's "after a daemon restart the consumer observes
   first" (permissions.md X25; runtime.md 12.2).
4. Then it sends what is owed (section 6.2: orders, and the outcomes of commands). An
   order is given again at every binding and acted on once per id, so it does not matter
   whether an earlier sending arrived.
5. From then on, in any order: commands above the position, one unit each; output above
   its position, in pages; sidecars connect and their frames are carried.


### 5.3 What a cut-off link is to a sidecar

**Exactly a daemon that is not there**, which a sidecar already lives through ("A daemon
restart … does not stop sidecars or agents: they reconnect", runtime.md:42-43).

- When the link ends, the machine service closes every sidecar connection. While it is
  down it answers a sidecar's connect with 503 and no upgrade, which the sidecar already
  takes as "not a refusal … the sidecar tries again" (sidecar.md:499-500).
- The sidecar's harness runs on and its file records everything. It takes nothing, since
  it has no binding.
- When the link is back the sidecar's next try is upgraded, and its `hello` is a fresh
  snapshot. The data service binds, sends `owed`, then `events {after}`; the sidecar
  replays its rows. All of this is sidecar.md 3.5 as built.

So the sidecar, its protocol and its file do not change, and "kept locally" for everything
a sidecar reports is the file it already writes.

### 5.4 One link, by its identity (S8) [r2]

A machine can open a link while the data service still holds an older one of it: a
connection that died on one side only, a machine service that started again, a second
`workriver link` by mistake. The rule is the one `agents` has for a sidecar's connection
(runtime.md 12.1), one level up:

- **Every link has an identity the data service gives it when it is accepted, never used
  again in the life of the process.** Every frame, every answer and the link's end are
  queued with it.
- **At most one link of a machine is bound. [r3] A `hello` that passes section 5.2's
  checks ends the bound one, in the same unit and with everything an end does**: the
  sidecar bindings that link carried are gone (section 6.4), and its sidecar connections
  are closed. Then the new one is bound. Revision 2 let the old link's end count for
  nothing and so left its bindings standing with no event that could end them.
- **What comes later from a link that is not the bound one is dropped**: a frame, an
  answer to a read, a report, and its own closing, which was already accounted for.

- **A sidecar's connection is named by its link and its own number**, on both sides. The
  machine service upgrades a sidecar only on an answer that names that request and came on
  the link it still holds; when a link ends, every upgrade it was asked for is answered
  503, and every sidecar connection it carried is closed. The data service, for its part,
  queues `Connected` with the link's identity and drops it if that link is no longer
  bound. A token accepted through a link that then drops binds nothing.
- The binding of a sidecar is checked as it is today, apart from all of this: the agent
  and generation come from the token, and a notice whose connection is not the one bound
  is dropped (runtime.md 12.1).


## 6. The link, downward: what the data service wants done

### 6.1 To a living sidecar

**What stands of [delivery.md](delivery.md), unchanged:** the base rules B1 to B7, the
states (its section 3), and every transition from the hand on (rows 7 to 25, but 17a).
The sidecar asks (`take`); the keeper commits `handed` and gives one (`ask`); the sidecar
acts and reports; the keeper writes the state. `more`, `owed`, `ask` and `events` travel
the link inside the sidecar's connection. The keeper of every delivery is the data
service.

**[r2] What does not stand, and is written again with [inputs.md](inputs.md).** Revision 1
said one word changed. That was wrong: everything delivery.md says about a thing
*arriving* rests on replication.

| In delivery.md | Rests on | Becomes |
|---|---|---|
| "The side that keeps the delivery" as the actor S of every row (delivery.md:34-35, section 4's legend) | Two keepers | The data service |
| Rows 1 to 6c and section 4.1: a thing is written in one place and *arrives* on its side later, "when project state is current and settled … in `ord` order" for the project stream, "in the order it came to this machine" for a machine stream (delivery.md 4.1) | inputs.md 1.6, which goes | **A thing and its delivery row are written in one unit** (S1). There is no arrival apart from the writing, and one order: the order of those units |
| "A thing the keeper has not come to know has no row" (delivery.md section 3) | The same | Goes: there is no such time |
| Row 6b and section 4.2: a take-back read before its object at arrival | The same | A take-back is decided in the unit that asks, against the row as it is (rows 4, 8, 20 stand) |
| Section 6: two numbers, the order number copied from the thing and the arrival number | The same | One number. To be confirmed in the rewrite: B6 needs an order, not two |
| Row 17a; the reason `input_lost`; row 5's "any machine away" as a cause of its own; row 18a's "the agent's row first, then P's rows" | The page machine; the emergency; two streams | Go. Row 5 is S5 |

So delivery.md is revised in two parts: from the hand on, the keeper's name only; up to
the hand, with inputs.md 1.1 and 1.6, as one design task (section 12).


### 6.2 To the machine service itself

The machine service is the second thing that can touch objects on its machine (S2). It is
given work as a sidecar is, less one step: **it does not ask**. A sidecar asks because it
states a situation that decides what fits (`free`, `turn`, `open`); every act below is
possible whenever the machine is there (as a close is: "Always", delivery.md:69), so there
is nothing to state. The data service sends an order after the unit that makes it owed,
and at every binding of the link sends everything owed.

| The order | The row it is owed from | Its action id | What comes back | Rule |
|---|---|---|---|---|
| Spawn a claimed launch (permissions.md X25) | The agent's row `starting` at a generation, with the tokens issued in that unit | `launch:<agent>/<generation>`, as built (sidecar.md:877) | The launch's time left (below); then the sidecar's `hello`, or a failed launch from the action record | S4 |
| End the child of a generation (`kill`) | **[r2]** What the consumer ends a child for today, unchanged: above all the launch deadline passed with the row still `starting` (sidecar.md 2.7). **Never a close asked while the row is `starting`**: that close waits as a delivery, is handed when the generation binds, first in what is owed, and the sidecar closes at once; if the launch fails the close is carried out as any close of a dead generation (the user's decision 86; W29; delivery.md section 9). Revision 1 mapped that close to a kill, against the decision | The launch's | The child's exit, as an observation; or "cannot be done now", and the deadline stays owed (sidecar.md 2.7) | S4 |
| Look at a generation (`observe`) | Any agent row not closed whose generation has no binding | None: a look writes nothing | `dead`, `not known` or `not started`. With `not known` the machine owes the next look, as now ("Whatever answers 'not known' for an agent owes the next look", README section 3.4) | S2 |
| Read a dead generation's file | `agent_unread` not `read` (data.md:635) | None: a read | Its notices above the position, then its action record; or "unreadable" | S3 |
| Close what a dead generation left (delivery.md section 9) | A close delivery the data service has committed `handed` for a generation known dead | `close:<thing>` | The sweep's end, from the action record | S4; B4 |
| A sweep (inputs.md 2.4) | `order_receipt` `accepted` | `order:<order id>` | Per process `ended`, `alive`, `unverifiable` | S4 |
| **[r2]** Store the outcome of a command (section 7) | The outcome's row | The command's: its table and `seq` | "Stored", and whether a caller heard it | S4 |
| Detect harnesses; run the behaviour test (X13, X22) | The user's request (W33, W34); the link's binding | None | What was found | S2 |

**Every method of the runtime that returns a value today becomes an order and a report.**
The seam is the one `agents` already has ([runtime.md](runtime.md) 12.8: "publish frames,
receive notices"). Its rule, "Every method returns without waiting for another process"
(runtime.md 12.8), holds across a link only if `spawn`, `kill`, `observe`, `evidence`,
`notices`, `processes`, `deadline` and `second_marker` stop returning what the machine
shows and bring it as an event instead, as `sweep` and its `Swept` already do. Measured:
23 call sites of those eight in the consumer and the modules around it (section 11.3).

**The launch deadline [r2].** Revision 1 left this open; it is decided by what
sidecar.md 2.7 already says, and nothing is added. **The deadline is the machine's: made,
kept and read there.** "Its origin is the machine's": the record in `machine.sqlite`,
made when the launch is first asked, on the boot's own clock; "it is read where the
effect is made": `spawn` refuses a launch that is past it; "the timer is a prompt, not
the deadline" (sidecar.md 2.7). Across a link the only change is who holds the prompt:

- The machine answers the launch's order with the time left by its own clock. A boot
  clock means nothing on another machine, so a duration travels, never a time.
- The data service arms its timer for that duration. When it fires it asks the machine,
  which reads its record: not yet due, and the timer is armed again; due and still
  `starting`, and the kill of the table above is given.
- A start on a machine that is cut off has three states of evidence, and each is a row of
  sidecar.md 2.7's table already:

| What is known | Is | By |
|---|---|---|
| **[r3]** The machine has no record of the launch: the order was never given, or was sent and did not arrive. The data service cannot tell these two apart and does not need to | The row is `starting`. While cut off, with "its machine is cut off". The order is owed and is given at every binding (S4); the machine acts on it once, makes its record then, and the time counts from then. Nothing can start late: `spawn` comes only with the order | S4. Revision 2 claimed that after a sending "the machine holds the record"; it may not |
| The machine has the record: the order arrived, and what came back was lost or the link dropped | The order given again is answered from the record, with the time left. **A link's return is to this row what a daemon's restart is today**: its `hello` binds if it lives, and its "up" completes the launch, before the deadline or after it; past the deadline and still `starting`, the machine service is asked to end the child it holds; if it holds none (it started again meanwhile), nothing of workriver ends it and the page shows "starting: it did not come up" with its processes | 2.7's last two rows: "the deadline gives the right to end a launch, it ends none by itself"; decision 88 |
| The machine cannot read its record (`machine.sqlite` lost or unreadable) | It says so. No time is known and none is made up: the page shows "starting: it did not come up" with that machine's processes, at once | 2.7: "a row found `starting` with no such record keeps no time and arms no timer … the record is not made up either" |
| The child is held and the link is up | As built | 2.7 |


A row `starting` is never made `lost` by a link's end: `lost` says a binding was there and
went (runtime.md:140-141), and a generation that never said `hello` had none.


### 6.3 Reads the machine answers (S6)

Request and answer over the link, with an id, written nowhere. A link that drops fails the
read, and the page says the machine is cut off.

| The read | Was | Now |
|---|---|---|
| A line's diff (R17) | P11, on the line's machine | The same, through the link. The checkout is the machine's |
| A row's `raw`, the harness's own frame (decision 98) | The agent's file, on its machine | The same, through the link (section 8.2) |
| A machine's processes and leftovers (R19); its load (R20) | The machine's own | The same, through the link |
| An agent's output (R13); an approval's whole request (R11) | P8: fetched from the agent's machine | **Not a read of the machine any more**: both are rows of the data service's output file (U4) |
| An attachment's bytes (R16) | P7: fetched from `held_by` | The data service's (section 8.4) |

### 6.4 While a machine is cut off (S5) [r2] [r3]

**Three facts, kept apart.** Revision 2 said it three ways (S5: nothing changes; sections
4 and 9.2: agents that had a binding are `lost`; section 8.3: all its agents show `lost`).
This table is the one statement; S5, section 4, 8.3 and 9.2 point here.

| The fact | Where it is | What a link's end does to it |
|---|---|---|
| Whether the machine can be reached | The process's knowledge of its bound link; `machine` keeps when it was last heard | The page shows "cut off since" that time, on the machine and beside each of its agents |
| An agent's own state | Its row | **A row whose generation had a binding becomes `lost`** ("the connection is gone; not known dead", runtime.md:140-141). Every other row keeps its state: `starting` (it never had a binding), stopped or known dead, closed |
| A delivery's state | Its row | Nothing. Every delivery keeps the state it has |

What follows for each thing:

| What | Is |
|---|---|
| A delivery `waiting` or `unclaimed` for one of its agents | Stays so. The page: "not delivered: the machine is cut off" (the words of inputs.md:57). The sender can take it back (delivery.md row 8) |
| A delivery `handed` or `taken` | **Stays `handed` or `taken`** (delivery.md rows 19 and 20: "Nothing"). Whether the `ask` reached the sidecar is not known. It cannot be taken back: "a recorded attempt cannot be unmade" (B4). When the link is back the same generation's `owed` gives it again and the sidecar "answers from its file and never acts twice" (row 12); if that generation is found dead, row 17. The page: "handed; its machine is cut off since" the time |
| A stop or a close | The same two rows: `waiting`, or `handed`. Nothing can reach the harness meanwhile |
| A start claimed for it | `starting`: section 6.2's table |
| A sweep, a close of a dead generation, the outcome of a command | Owed; given at the next binding |
| A `lost` agent | No new generation is claimed for it (X10), so nothing is started twice |
| A read of section 6.3 | Refused: "the machine is cut off" |


### 6.5 A machine that is removed [r4]

**The gate.** Everything the data service wants done on a machine is given on that
machine's bound link and nowhere else (S4), and a link binds only to a machine whose row
is `active` (section 5.1). So for a `removed` machine nothing is given, of any kind: a
delivery, a start, a sweep, a close, an outcome, a look, a read. This holds for what is
listed in section 6.2 and for whatever is added to it later, because it is a property of
the way out and not of each thing. **[r5] Removing a machine whose link is bound ends
that link, in the removal's unit and before anything else is dispatched**, with
everything an end does by section 5.4 (its bindings gone, its sidecar connections closed,
what comes from it later dropped). The gate is "`active`", so a link cannot outlive it.

**Starts.** A start is intended before any agent's row exists: X12 for each open project,
X1 for an intent delegated to a machine. Both name a machine (section 10, row f), and
both get the one condition "its machine is `active`". This is needed without any restore:
a manager may now run on any machine, and that machine may be removed. **[r5] That
condition only holds a start back; by itself it would let the start happen the moment
the machine is joined again**: an intent delegated before, with no team yet or with a
start asked and not tried, would be claimed by X1 with no act of the user. So removal
also ends the intended starts (the table's last row but one), and joining a machine
starts nothing.

**What removing writes**, in the removal's unit. It is bookkeeping, so that roles are
free and senders are told; if a kind were forgotten here its row would stay as it is,
shown with "its machine was removed", and still never be given.

| Of that machine | Is written | By |
|---|---|---|
| Each agent not closed | workriver's own close of its present generation. Its arrival closes the agent | delivery.md row 6 |
| What waits for such an agent: a message, an answer, a stop | `moot` (`agent_closed`). **[r5]** A message that was for a role goes back to `unclaimed`, for the role's next holder, whether it was never tried or was tried and proved not made (it came back to `waiting` by row 14a); its count of attempts recorded and not made is kept | Row 9, as it stands |
| A message, an answer, a stop `handed` or `taken` there | `unknown`. Its evidence is a file on a machine nothing will read again, which is row 17's "a file that cannot be read" (X7: "`unknown`, never a wait"). This is the one sentence removal adds: for these rows a removed machine counts as one whose files cannot be read | Row 17 |
| A close, `waiting` or `handed`, the one written above included | **Nothing.** Row 18 has the daemon end what the generation left; nothing can touch a removed machine (B5), so no attempt is made and none is recorded as made. It stays as it is. What still runs there is not known | Row 18 does not apply |
| **[r5]** A start intended for that machine and not carried out: an intent delegated there with no team, or with `start_try` above `team.tried`; an open project whose manager runs there | **Ended as a failed start**, the state a launch that failed leaves: the team `failed` with the reason "its machine was removed" and `tried` at `start_try`; the manager stopped after a failed launch. Each then waits for the user's `intent start-again` or `project start-again` (W13, W6; X12: "after a failed launch it stays stopped") | S9: nothing resumes. No new state and no switch on the project |
| A sweep accepted, a start claimed, anything else owed | Nothing. It stays as recorded | The gate |
| Outcomes of commands owed to it | Deleted: nothing can carry them (section 7) | — |

**Joining again** is the user's act (W7), under the same machine id. From then the gate
is open for that machine, **and nothing starts by it [r5]**: every manager and every team
of that machine was left as a failed start, so each is started by the user (`project
start-again`, `intent start-again`); an intent that should run elsewhere is superseded,
as before. Revision 4 had X12 start managers at the join and missed that X1 would start
teams. What was left `waiting` or `handed`
for the closed generations is not given to the new ones: a close names its generation,
and a sweep or a start its action id, which the machine's fresh record does not hold, so
**before the gate opens the join's unit ends each of these as "not known: its machine was
removed"**. That is one statement over what is owed to the machine, by the gate's own
read, not a list of kinds.


## 7. An agent's commands

**An agent's command line talks to its own machine's service, which forwards** (manager
b). Kept: it is today's rule ("An agent's commands reach its own machine's daemon only",
runtime.md:40), the agent needs no route and no credential of another machine, and the
command needs a place on its own machine to be written before it is sent (S3).

**A command that writes is an event (S3): a row first, whether the link is up or not
(designer).** The machine service writes it to its command table and sends it. The table
has an identity made with it (S8). A row holds: `seq`; the request and the credential as
given; the version that wrote it; whether its caller still waits; and, when it has one,
its outcome.

**[r2] Every command ends in exactly one outcome, and its author can learn it.**
Revision 1 had three holes here (an answer lost with the link, a unit that fails every
time, a machine that is removed) and patched none. All three close with S4 and no new
rule: **the outcome of a command is something the data service wants done on a machine**,
namely "store this outcome". So it waits as a row and is given until the machine reports
it stored.

1. The data service applies each command once, in `seq` order, each in its own unit. That
   unit writes what the command does or nothing (a refusal), moves the position, and
   writes the outcome's row: `recorded` with the result, or `refused` with the reason.
2. The outcome is sent on the bound link, and again at every binding while its row is
   there. The machine service writes it into the command's row, once (asked again, the
   row already has it); answers the caller if it still waits; then reports the outcome
   stored and whether a caller heard it.
3. On that report, in one unit, the data service deletes the outcome's row; **and when no
   caller heard a refusal, it writes one system message to the command's agent**
   (delivery.md B7: "whoever sent it is told when its fact did not become true").
4. `workriver kept` shows a caller **its own** commands and their outcomes **[r4]**: the
   rows that came with the token it is asked with. The table holds the credential each
   command was given with (above), so this is a comparison of two values on the machine;
   it authorizes nothing and reads nothing of the data service, and works while cut off.
   Revision 3 listed the whole table, which would have shown a blind reviewer the
   commands of others.
   reads nothing of the data service and works while cut off.

| What happens | The caller is told | The end |
|---|---|---|
| The link is up and the answer comes | The answer, as today | Step 2; heard |
| The link is down when the command is given | At once: **"kept on this machine as number N; not recorded yet"**, with an exit status of its own | Steps 1 to 3 when the link is back; unheard. A refusal is told by the system message; a result is read with `workriver kept N` |
| The link is lost while the caller waits, before or after the apply | The same "kept" | The same. Whether it had been applied makes no difference: an outcome applied and not stored is still owed. **This was revision 1's stated limit; it is gone** |
| **[r3]** This command's unit fails, while the store commits other units | Nothing yet | The position does not move and the link is dropped, as a binding is for a notice (sidecar.md 3.5); the machine links again and the command is tried again. A count, a row (machine, table, `seq`) written in a unit of its own, goes up by one each time; a command applied, or a link that ends for another reason, clears it. **When the count reaches the limit it ends `refused`: "could not be applied", with the error**, in a unit that writes only the position, the outcome and the count. The machine's page shows it; the commands after it go on. **The limit is a policy, not a consequence of S4: three, the number sidecar.md 3.5 uses for a report**, and it can be another number |
| **[r3]** The store commits nothing at all | Nothing yet | **Nothing is promised, for any command of any machine.** The count cannot be written either, so nothing is counted and nothing is refused: every command waits where it is, in its machine's table, and is tried at each link. This is the service failing, shown as that on the page and in its log, and it ends when the store works again. Revision 2 let the third try write a refusal into the store that was failing |
| **[r3]** The machine is removed by the user while it holds commands | — | Its `hello` is refused with the reason `removed`, and so is every later command given there, at once and unkept. **The rows it already holds are left as they are.** A row without an outcome stays without one: it may have been recorded and its outcome not yet stored, and the machine cannot know. `workriver kept` shows it as "no answer: this machine was removed; it may or may not have been recorded". Revision 2 wrote `refused` into those rows, which could turn a recorded command into a refusal and have its caller do it again. The removal's unit deletes the outcomes still owed to the machine: nothing can carry them (section 6.5) |
| The machine never links again | — | The rows stay without an outcome, which is the truth: nobody knows. Before removing a machine the page says when it was last heard, which of its agents are not closed, and that what it kept since will get no answer |
| The machine's version differs (question 13) | "Kept" | No link, so no outcome, until it is upgraded. A command is applied only by the version that wrote it; an older one is `refused: written by another version` at step 1 |
| A read (`task show`, `chat read`, `brief`) while cut off | Refused at once: "this machine is cut off", with an exit status of its own | Nothing is kept: a read has no effect to keep, and no copy of the data is on the machine |

What follows, without more rules:

- **A kept command returns no result to its caller.** A command whose caller needs the
  result to go on (a teamlead's `task add`, then `task assign` with the new id) leaves
  that caller without it until the link is back.
- **Nothing takes effect locally.** A worker's `task deliver` given while cut off reaches
  its teamlead when the link is back, also when both are on the same machine. This is the
  price of S1, and it replaces README section 10's consequences 1 to 3
  (README.md:1274-1278); question 1.
- **[r2] What a machine can promise about an agent that is cut off, and no more.** A
  write is kept and its caller told so. A read fails, and says why. Nothing new is
  delivered to the agent. What the harness and its model do with a failed read or a
  "kept" is theirs: go on, try again, or stop. Revision 1 said agents "finish the turn
  they are in"; nothing guarantees that.
- **[r2] The always-on machine's own agents get no "kept" while its process is down.**
  Their machine service is that process (section 3), so their command line finds nothing
  listening: it fails with "workriver is not running", and nothing is written. This is
  what happens on one machine today.
- **Authorization is at the apply**, in the command's unit, as for every command
  (permissions.md rule 3). A command kept for a generation whose token has ended by then
  is refused, and told.
- **A machine that restarts while cut off loses nothing of this**: the table is a file.
  Callers that waited are gone, so their commands end unheard.
- The command table is not trimmed in the first version, as an agent's file is not
  (runtime.md:130-131).


## 8. The output

### 8.1 Its path (U4, U5)

1. The sidecar writes an event row to the agent's file, as now. Nothing in the sidecar
   changes.
2. The sidecar's `head` ("The output grew", at most one per 200 ms, sidecar.md:600) is
   read by the machine service and goes no further.
3. **[r2]** The machine service reads the file read-only above the output's position,
   with the reader that exists (sidecar.md section 7), and sends what it returns, in the
   reader's own three forms (`workriver-sidecar`'s `Item`):
   - **Rows**: at most 500 rows or 4 MiB a page, the reader's bounds
     (sidecar.md:2703-2704). It asks for the mapped columns and never `raw`.
   - **A row larger than a page.** The reader gives only its lengths for such a row, and
     its body is read in pieces of at most 4 MiB by the reader's `part`. Revision 1
     passed over this, and a row of that size (an approval's whole request can be one)
     would have been skipped or read again without end. It is sent piece by piece, and
     the position counts the bytes of it that are stored.
   - **A row that cannot be read**: sent as that, with its `seq`. It is stored as
     "unreadable"; nothing is made up.
   - **A page with no rows.** `frame` rows are left out of such a read, and "every read
     also returns the `seq` it looked up to" (sidecar.md:2708-2711). The position moves
     to that `seq`, so a stretch of them is passed once.
4. **[r2]** The data service appends to the second file in one transaction per page or
   piece, and moves the output's position with it. A large row's pieces are kept apart
   until the last one, whose transaction writes the row whole.
5. After the commit the page service tells the subscribed pages that this agent's output
   grew; a page reads after the last position it has ([perf.md](perf.md) item 14).

**What names a row of output (S8) [r2].** `seq` counts inside one file, and a file can be
made again in its place, with another identity and a `seq` that starts over
(sidecar.md 3.5). Revision 1 keyed rows by agent and `seq` and kept the old file's rows,
so the new file's rows would have met the old ones' keys, and a reader holding a high
`seq` would never have seen them.

- The data service notes each file of an agent the first time it stores from it: its
  identity, and its order among that agent's files (1, 2, …).
- **A row of output is named by its agent, its file and its `seq`.** The table's columns:
  the agent, the file's order, then the file's own (`seq`, `generation`, `turn`, `kind`,
  `at`, `body`).
- **A reader's position is the file's order and a `seq`.** A read "after" a position
  gives the rest of that file, then the files after it. So every row is reached once, in
  the order it was written, across any number of files.
- What refers to one row says the same three: an approval's whole request is the
  `request` row of that file at that `seq`.
- The read keeps the reader's forms: a row, a large row with its lengths and its pieces,
  an unreadable row.

Other consequences:

- **Output yields to everything else on the link (designer)**: a page of output is sent
  only when no other frame waits. After a long cut-off the backlog of output must not
  stand in front of a close or a command. Whether one connection carries both without a
  second one is OPEN 3, as it was for sync (sync.md:34-35).
- **[r4] So output has no bound on how far behind it can be.** A row that the main file
  already names (an approval's whole request) shows "not arrived yet" until it comes,
  for as long as other frames keep coming. Nothing here bounds that time, and revision 3
  was wrong to call it "the last moments". The smallest change that gives a bound is to
  let one page of output pass after every so many other frames; it is not adopted before
  OPEN 3 says whether the wait is ever long.
- **The reads of an agent's output, and of an approval's whole request, are reads of the
  data service** ([permissions.md](permissions.md) R13, R11). They work while the agent's
  machine is cut off, up to the last row that arrived.


### 8.2 What is trimmed where, and when

| | On the agent's machine | At the data service |
|---|---|---|
| The mapped rows | Kept. Nothing is deleted from an agent's file, as now (runtime.md:130-131): it is also the evidence a dead generation is settled from | Kept |
| `raw` (decisions 98, 99) | Kept there, whole, as decided. **It is not sent (manager e, kept)** | Not there. The page's "the harness's own frame" is a read of section 6.3 |
| `delta` rows | Kept | **Kept, in the first version (designer; manager e proposed deleting them once the whole item is stored).** They must be sent in any case: the live view is drawn from them. Deleting them afterwards is a second mechanism whose saving is not measured: OPEN 2 |

- **Why `raw` stays behind.** It is as much again as everything else ("The file grows by
  about as much again as it holds", sidecar.md:847), nothing of workriver's rules reads it
  (sidecar.md:821-823), and decision 98 asks that it be kept, which it is. What changes for
  the user: a frame cannot be shown while its machine is cut off, and is gone if that
  machine's disk is. Question 9.
- **The first version deletes nothing anywhere.** The always-on machine's disk then holds
  the output of every agent of every machine; the warning at 10 GiB (sidecar.md:2722-2723)
  moves there.

### 8.3 What the page shows of a machine that is cut off

| On the page | Shows |
|---|---|
| The machine | "Cut off since" the time its link ended, and its version. Never "offline" as a guess about its agents |
| Its agents | **[r3]** Each in its own state, by section 6.4's table (`lost` only where a binding was), with "its machine is cut off since" the time beside it |
| An agent's output | Everything up to the last row that arrived, with a line: "the machine is cut off; output up to" that row's time. What the agent wrote after is on its machine and arrives when the link is back |
| What the user sends to its agents | "Not delivered: the machine is cut off". What was already handed: "handed; its machine is cut off since" the time (section 6.4) |
| A line's diff, a frame, its processes, its load | "The machine is cut off" |

### 8.4 Attachments (designer)

An attachment's bytes go to the data service and are kept in a directory beside the two
files. The reason is U4's, word for word: fetching them from the machine that holds them
adds a delay and leaves it unclear who answers for them, and they would be unreadable
while that machine is cut off. `attachment.held_by` (data.md:620-622) goes. `files` is not
built yet (its module is three lines), so nothing is removed. Question 12.

## 9. The cases

### 9.1 The laptop closes

| The laptop is | What happens | When it opens again |
|---|---|---|
| Only where the application is open | Nothing, anywhere. Agents work on. Messages for the user, gates and approvals gather under "needs you" | The page reads again |
| Also a machine with agents | It is a machine that is cut off: section 6.4 for the data service, section 5.3 for its sidecars, section 7 for its agents. Its processes are frozen by the system, not ended | Its link and its sidecars connect again; section 9.2's last row |
| The only machine (one machine alone) | Everything stops together, as today | Everything goes on. No link was lost: it is inside the process |

### 9.2 A team machine is cut off

| On | What is true | Rule |
|---|---|---|
| The data service | Section 6.4's table: the bindings are gone, nothing else changes; orders for it are owed | S5; 6.4 |
| The page | Section 8.3 | S6 |
| Its sidecars | 503 at each try; they take nothing | 5.3 |
| Its agents | **[r2]** A harness that still reaches its model runs on. A command that writes is kept and numbered; a read fails. No agent gets a next message, also not from an agent beside it. What each harness does then is its own (section 7) | S5; 7 |
| A request for the user raised there (an approval, a gate) | Recorded in the sidecar's file, or kept as a command. It reaches the user when the link is back; its harness waits until then | S3 |
| The output | Gathers in the agents' files | 8.1 |
| **[r2] The machine restarts while cut off** | Its sidecars and harnesses die with it. The command table, the agents' files and `machine.sqlite` are files and stay. Every position is the data service's. When the link is back the looks find the generations dead, their files are read from the positions, and what was handed to them is settled from the files (delivery.md row 17) | S3 |
| **The link returns** | `hello` and positions; kept commands are applied in their order and their outcomes stored, a refused one told to its agent; each sidecar binds, is given `owed`, and replays its notices above the position; output is sent from its position, behind everything else; orders owed are given; agents not heard of are looked at | 5.2 |

### 9.3 The always-on machine restarts

| What restarts | What happens | What is lost |
|---|---|---|
| **The process only** (an upgrade, a crash) | Every link ends. To each other machine this is section 9.2, for as long as the process is down. Sidecars and agents on the always-on machine itself are not ended: they reconnect (an acceptance item of N2, runtime.md:42-43). **[r2] Their commands are not kept meanwhile: they fail** (section 7). When the process is up, its own machine service links first, inside the process, and is to it what any machine's return is. The page shows "not reachable" and tries again | Nothing that was committed, and what other machines told meanwhile is in their files. What the always-on machine's own agents tried to record while it was down is not recorded: their commands failed and said so |
| **The whole machine, with agents running on it** | Its sidecars and harnesses die with it. Every other machine is cut off until the service is up. When it starts, its own machine service looks at each of its agents and finds them dead; each dead generation's file is read; what was handed to them is settled from it (delivery.md 5.2); a manager and a teamlead are recovered by X10, what the dead start left ended first (decision 94) | The turns that were running on that machine, as after any crash of a machine today (README section 10, consequence 13) |
| **The machine, and the service is not started** | Everything waits, on every machine | Nothing; but nothing moves until the user starts it. **So the service must start with the machine** (manager i; question 7) |

A sign-in session ended at every start of the process ("A session lives no longer than
the daemon instance that issued it", page.md:1710-1712). With U7 it does not: sessions are
stored, and a restart signs nobody out (section 4.1).

### 9.4 The always-on machine is lost [r3]

There is no second copy that takes over. What exists is a backup.

**A restore resumes nothing (S9).** The restored data is a new installation. Judged
against the alternative revision 2 built (keep everything that still runs, and match it
to the older data): that needed a counter that could repeat, a way to ask a living
sidecar what it had done before binding it, a rule for every state a delivery, a role's
message and a claimed start could have had at the backup's moment, and two answers to one
command. Each was a real case, and each is a case only because something from before was
carried over. Carrying nothing over leaves none of them. What it costs is below, and
question 14 puts it to the user.

**Moving the always-on machine on purpose is not a restore [r4]**, on two conditions:
**no agent of that machine itself is running, and [r5] no repository is a local path on
that machine outside the directory that is copied.** A repository may record a path that
exists on one machine only (runtime.md 7; "a repository that records a local path lives
on that machine only", sync.md:207-208): its checkout does not move with the service's
directory, and after the move a diff or the next start of work would not find it. Such a
repository is first given a remote all machines reach, or the user moves the checkout to
the same path on the new machine. Stopping the service does not stop the
sidecars on its own machine (section 9.3); they would go on writing to files that are
being copied, and their locks and processes do not move with a copy. So: close the agents
that run on the always-on machine (or have none there), stop the service, copy its
directory, start it on the other machine, and name the new machine on each machine. Then
the files are the present ones and the installation is the same, every link binds as
after a restart, and nothing is lost. Moving work that is running on that machine is not
designed.


**The backup.** `workriver backup <to>`, run on the always-on machine, copies the main
file as one snapshot, then the output file as one snapshot, then the attachments'
directory. The main file's moment is the backup's. The other two are taken after it and
can only hold more, which is harmless: nothing in them is rewritten or deleted (section
8.2), and what they hold beyond the main file's moment is named by nothing. When it runs
is the user's schedule: workriver installs nothing into the system (runtime.md:456-457);
question 8. A continuous copy by an existing tool was not evaluated: OPEN 6.

**What a backup does not hold [r3] [r4].** Output travels behind everything else (section
8.1), so the main file can name a row of output that has not arrived: an approval is
recorded from its notice, and its whole request is a row of output. In running this shows
as "not arrived yet" and fills in. A backup taken then holds the reference and not the
row, and after a restore nothing brings it: such a reference shows **"its text was not in
the backup"**. No order of copying avoids this. **There is no bound on how old such a
reference can be**: output can stay behind across several backups (section 8.1), so an
approval recorded hours before a backup can be without its text after a restore. It
concerns history only: every request open at a restore is ended with its agent.
Questions 8 and 14 say it to the user; OPEN 11 measures how often it happens.


**`workriver restore <from>` [r4]**, run from a terminal on the new always-on machine with
the service stopped, puts the three in place and, in one unit of the main file, does
three things:

| It does | Because |
|---|---|
| Makes a new `installation` | S9, S8. No machine's link of before binds |
| Removes every machine: each row becomes `removed`, by section 6.5 as it stands | S9. From that unit on nothing is given to any machine, and nothing starts: every dispatch and every start reads that state. There is no list of what the restore ends |
| Deletes every sign-in session, and the password's hash | Restored sessions include ones the user signed out of, and the hash may be a password the user replaced because it was known. The password is set anew with `workriver account password` (section 4.1) |

Then the user joins each machine again (section 6.5), the one the data service now runs
on included if agents are to run there.

**What still runs on a machine from before [r4].** The machine's page of leftovers will
not list it. As built, a process is listed when its marker carries the tag of the data
directory the service runs on and that directory has its records (`processes.rs`); a
machine joined again starts a fresh set (section 5.1), so the old processes carry another
tag. Revision 3 promised they would be listed and swept from the page; that was false.
What holds: **`workriver machine join`, run by the user on that machine, looks first with
the old set**, with the enumeration as built, lists what still runs from it, and joins
only when that is empty or the user has it ended there and then. Not verified: that the
enumeration can be run by the command without the service. If it cannot, the honest limit
is that the command prints the old processes it can see and the user ends them by hand.


**What it costs, said plainly.**

| | Is |
|---|---|
| Everything recorded only at the data service since the backup: what the user typed and decided, what agents recorded, their output | **Lost.** Output stays in the agents' files on their machines and can be read there by hand; workriver does not show it |
| An approval recorded before the backup whose text had not arrived | Without its text, however long before the backup it was recorded |
| Every agent running at the time | Closed with its machine. Every machine is joined again by the user; **[r5]** no team and no manager starts by that: the user starts each again, from the tasks as the backup has them |
| Work done since the backup | The code is in git on the machines and is not touched. The records of it (deliveries, findings, evidence) are gone, so a task done since shows as not done, and an agent started on it finds the work there |
| A message that waited for a role at the backup's moment | Given to the role's next holder, though the earlier one may have acted on it since. The data says it was not delivered, and by S9 that is what is true of this installation |
| What was handed to an agent at the backup's moment | `unknown` |
| The lost machine's own agents | Gone with it |


### 9.5 What does not follow from the rules

Stated rather than hidden in a table:

1. **Who opens the link** (section 4): a choice by the user's network, not a consequence.
2. **The limit of three** for a command whose unit fails (section 7): a policy.
3. **[r3]** Revision 2 listed here that a restore repeats a replayed message. Nothing is
   replayed now.


## 10. The manager's additions, judged

| | The addition | Judgement | Why |
|---|---|---|---|
| a | All rules run in the data service only | **Kept**: it is S1 | A rule that ran on a machine would need that machine's copy of the rows it reads, which is what is being removed |
| b | An agent's command line talks to its own machine's service, which forwards | **Kept** | Section 7 |
| c | The page service and the data service are two modules of one process at first | **Kept** | Section 3 |
| d | While cut off a machine only stores and resends, each item with a number; nothing takes effect locally; an agent finishes its current step and cannot get the next | **Kept, and made exact [r2]**: the number is a position in a file (S3); a kept command has one outcome its author can learn (section 7). "Finishes its step" is dropped: a machine cannot promise what a harness does. The user sees a team stop sooner than under replication: question 1 | S5 |
| e | `raw` is not sent to the data service; `delta` rows need not be kept there once the whole item is | **First half kept. Second half changed**: `delta` rows are kept for now | Section 8.2 |
| f | A machine id stays as an ordinary field where a record needs it; the per-row `owner` and its rules go | **Kept, with one addition**: where `owner` was the only place a fact was written, the fact gets a column. Found so far: the machine an agent runs on ("A row's machine is its `owner`", in `agents`' adapter) and the machine a project's manager runs on. The others have it already (`intent.machine_id`, `machine_harness.machine_id`, `repository.source_machine`) | S1 |
| g | The manager is an ordinary agent on any machine; "always on the page machine" and "stops with the page service" go; the page machine stops being a concept | **Kept** | With one keeper there is no page machine's side for a manager to live on. A project names its manager's machine as an intent names its team's; question 4 |
| h | Several applications may be open | **Kept**: S7. Nothing is built for it | The page service already serves a browser and the client (decision 140). The user's read position is one row whichever window moved it |
| i | The data service starts with the machine; a backup of the two files and the steps to restore; sessions that end with the daemon instance looked at again | **Kept. The third is answered by U7**: sessions are stored and do not end with the process | Sections 4.1, 9.3 and 9.4; questions 7 and 8 |

## 11. What goes, and what is new

Counts are measured on this branch (`eb1510f`), by `wc -l` and by counting matching lines
with `grep -E`; a line count of a pattern is how many lines name it, not how many will be
deleted. Estimates are marked as estimates.

### 11.1 Documents

"Names the page machine": 218 lines in 13 of the 14 files of `docs/design/next/`
(README 50, sync 28, permissions 25, page 22, changes 19, data 18, inputs 15, chat 11,
code 11, runtime 9, delivery 4, client 4, perf 2).

| File | Goes | Lines |
|---|---|---|
| [sync.md](sync.md) | The whole file, but its section 7's premise that code travels by git only | 208 |
| [data.md](data.md) | Section 1 (ownership and streams); section 2 (who writes what); section 4 items 2 to 5 and the key rule of item 8; section 5 (packets, the check, increments, the whole content, schema changes between machines) | 12-38, 40-74, 111-126, 152-317: 244 of 659 |
| [data.md](data.md) section 6 | `owner` in every table and key; the table `hub`; of 6.3: `seen_hub_n`, `seen_hub_machine`, `hub_dispute`, `packet`, `stream_progress`, `sync_state`, `route` as it is, `delivery_seen`, the four `chat_*` derived tables, `agent_position`'s `stream` | — |
| [inputs.md](inputs.md) | 1.1 steps 2 to 4 (the input reaches a side, the side answers, the answer syncs back); 1.6 (the predicate "project state is current"); 1.7; the cases 4.10 and 4.11 (the switch, the emergency) | 26-39, 175-214, 216-221, 553-595 |
| [chat.md](chat.md) | 3.1's ordering machine and the unplaced tail; 3.3's page machine on every read and mark-read; in section 4 the cursors' epoch | 103-125, 218-227 |
| [permissions.md](permissions.md) | 15 rows: L2 to L4; P1 to P6 and P8; W35; X4, X15, X20, X21. W24's state | — |
| [README.md](README.md) | Of the 40 one-way doors: 1 to 4, 10 to 13, 17, 26 and 34 (11 doors). Of section 10: consequences 1, 3, 5, 8, 9, 10, 12. The rows of N5 and N6 in 9.2 | — |
| [perf.md](perf.md) | Section 4's items 17, 19, 21 and 22 as written; the page machine number in section 3 item 1 | — |
| [delivery.md](delivery.md) | **[r2]** The side as keeper; arrival as a moment apart from the writing (rows 1 to 6c, sections 4.1, 4.2 and 6); row 17a; `input_lost` (section 6.1 here) | — |
| **[r2] (user, U10)** [permissions.md](permissions.md), [data.md](data.md), [code.md](code.md), [chat.md](chat.md), delivery.md | The merge queue: W19 to W21, the table `merge`, `queue_no`, `merge_result.with_turn`, the tail read and its accepted ceiling in code.md 4.6 (code.md:642). Resending: W31, `message.resend_of` (chat.md:53), chat's `resend` and `resendable` and the port's `resent` (chat.md:372; delivery.md section 11). Both were kept as built and not offered (decisions 74 and 113); U10 replaces that keeping | — |
| [page.md](page.md) 21.2 rule 2 (U7) | Points 1 to 4: the standing token, its file and the instance secret, the proof and its exchange, the one-time code, the session's life | 1655-1716 |
| [code.md](code.md) 4.6; page.md 21.2 rule 4 (U8) | Paged reads as a rule for every list | code.md:605-643 |

### 11.2 Code that exists and goes

`sync` and `link` are not built (`node.rs` names `sync` among what its caller still gives
it), so nothing of the exchange is removed: N5 and N6 as planned are work that is not
done.

| Where | Size now | Goes whole | Goes in part (lines that name it) |
|---|---|---|---|
| `workriver-store/src` | 2,837 lines, 15 files | `apply.rs` 174, `whole.rs` 227, `stream.rs` 76: 477 lines | `owner` 56 lines in 10 files; `packet` 68 in 11; `stream` 223 in 13; the content epoch 14 in 3. In `local.rs` (202) the packet and progress functions; in `store.rs` `trim` and `rebase_own_project`; in `check.rs` (182) the ownership rules; in `shape.rs` (184) the key rule; in `registry.rs` `Streams` |
| `workriver-store/tests` | 3,058 lines | `increments.rs` 230, `whole.rs` 186, `derived.rs` 139: 555 lines | To be written again, smaller: `migration.rs` 185 (three data directories), `check.rs` 252, `sessions.rs` 363 |
| `workriver-chat/src` | 3,525 lines, 5 files | — | The derived tables (`chat_unplaced`, `chat_late`, `chat_placed`, `chat_noted`) 83 lines in 4 files; the orderer and the recipient's side 99 lines in 4; the page machine (`Hub`) 40 in 3; the content epoch 38 in 4; `Side` 52 in 4 |
| `workriver-chat/tests` | 1,890 lines | `streams.rs` 128, `derived.rs` 80: 208 lines | `catching_up.rs` 386 and `positions.rs` 222 test the order in which a body and its place arrive, and the epoch: most of both. **[r2] `volume.rs` (78) does not go whole**, as revision 1 had it: its first test reads 60,000 messages back a bounded page at a time and checks that each page is older than the one before and that all are reached. One writer needs that as much; it stays, on `pos`. Its other two tests (the backlog placed a bounded number per unit; arriving on its side from a mark) go with what they test |
| `workriver-unit` | 644 lines | — | `Side`, and `write`'s first argument |
| The binary's next modules (`access`, `agents`, `delivery`, `merges`, `projects`, `work`, `http`, `dev`, `node.rs`) | — | — | `owner` 233 lines; `Side` 164; the page machine 148 (`access` 66, `projects` 36, `http` 30, `dev` 16) |
| `crates/workriver/tests` | — | — | `owner` 168 lines in 14 files; the page machine 199 in 11; `Side` 93 in 16; `packet` 48 in 8 |
| Sign-in (U7) | `http/session.rs` 219 lines | To be written again on the library | Lines that name the standing token: `access` 13, `http` 5, `dev` 10, tests 52. Lines that name the instance: `access` 3, `http` 11, `dev` 18, tests 55, the client 16, the page 19. `WORKRIVER_USER`: `dev` 2, tests 20, the client 4 |
| Paging of bounded lists (U8) | `tests/paging.rs` 867 lines; `http/wire.rs` 465 | Most of `tests/paging.rs` (what of it tests chat's and output's pages stays) | `ranked_no` 19 lines in `projects` and `work`; the signed position 5 lines in `http`; the page's "read to the end" helper is used in 9 places and goes |
| **[r2] (user, U10)** The merge queue | `merges` is 1,302 lines in 4 files | — | Lines that name the queue's number, the turn or the send back: `merges` 47, `http` 3, `access` 3, the binary's tests 19. The module's size after it is not estimated |
| **[r2] (user, U10)** Resending | — | — | Lines that name it: `workriver-chat/src` 35, its tests 2, the binary's source 55, its tests 75, the page 20 |

**What stays that one might expect to go.** The session a write is captured in
(data.md section 4 item 2) has a second user that is not sync: the change notice that says
where ([code.md](code.md) 4.5; `places.rs`, 347 lines, reads the changeset). So the capture
stays, for the notice alone; no packet is stored. Whether the notice should come another
way is two-way and not for now.

### 11.3 What is new

Sizes here are **estimates**, the designer's, to order the work; none is measured.

| New | Where | Rests on what exists |
|---|---|---|
| The link: its frames, the ssh child, the channel in one process, `hello` and its refusal | A module of the binary; `workriver link` | Nothing built. sync.md section 2 measured one hop of a kept-open ssh connection at p95 13.7 ms (sync.md:33-34), opened from the other end |
| **[r2]** A link's identity and the one bound link of a machine | The same module | runtime.md 12.1's rule for a sidecar's connection |
| The runtime's seam as orders and reports | `agents`: 57 call sites of the runtime's twelve methods in the consumer and around it, of which 23 are of the eight that return a value (`spawn` 4, `kill` 6, `observe` 7, `deadline` 2, `evidence` 1, `notices` 1, `processes` 1, `second_marker` 1) | runtime.md 12.8; `sweep` and `Swept` are the pattern |
| The machine service as its own assembly | `agents/sidecars/` is already the machine's half: 3,002 lines and 1,011 of tests, with `machine.sqlite` | It moves; it is not written again |
| The command table and the forwarder; "kept"; **[r2]** the outcomes owed and stored, the count of a failing command, `workriver kept`; the notice of an unheard refusal | The machine service; `http`; two local tables | sidecar.md 3.5's position rule and its count |
| The output's table, its sending and its position; **[r2]** the files of an agent in their order, a large row in pieces | A port of its own; the second file | `workriver-sidecar`'s reader: `read`, `part`, its three forms of item |
| The backup command; the installation id; a machine's columns; **[r4]** `workriver restore` (a new installation, every machine removed, sessions and the password cleared); what removing and joining a machine write (section 6.5); the join's look at the old set | The data service; the machine's command line | SQLite's online backup; delivery.md rows 6, 9 and 17; the enumeration of `processes.rs` |

## 12. What each existing file must change

Not done in this task. Each line is the change, not its text.

| File | Change |
|---|---|
| [README.md](README.md) | Section 1: the bullets on every machine's database, the one way to sync and the page machine (README.md:68-72, 80-84) become S1 to S7. The glossary: page machine, its number, side, both streams, packet and whole content go; data service, page service, machine service, the always-on machine, the link, cut off come. Section 3.3: the 11 doors of 11.1 go; doors 7, 8, 14, 15, 16 and 37 lose their streams and sides; section 14's doors here are added. Section 4: the picture of section 3 here. Section 9.2: N5 and N6 by section 13. Section 10: 1, 3, 5, 8, 9, 10, 12 go; 2 becomes section 7's sentence; 13 becomes section 9.3 |
| [data.md](data.md) | Sections 1, 2 and 5 go. Section 4 keeps one write connection, no write held across an external wait, and chat joining the caller's unit. Section 6 loses `owner` from every table and key; `agent` and `project` gain the machine columns of section 10 row f; `team` is one per intent; `chat_order` may become columns of `message`; **the table `merge`, `queue_no`, `merge_result.with_turn` and `message.resend_of` go (U10)**; the local tables of section 5.1 here come; `gate_receipt` goes if inputs.md's rewrite confirms it. Section 6.3 by 11.1. The rule that next's schema is still changed in place at version 1 (data.md:285-287) is what lets all of this be done without a migration |
| [sync.md](sync.md) | Removed. Its section 7's premise moves to README section 10 |
| [inputs.md](inputs.md) | 1.1: an input and what became of it are written in one unit. 1.5: a take-back is decided in the unit that asks. 1.6 and 1.7 go. `ord` and the arrival number are then one order; to be confirmed there, with delivery.md's arrival (one task). Section 4: 4.3 and 4.4 become "the agent's machine is cut off" and "the link returns" by section 9.2 here; 4.10 and 4.11 go; 4.12 and 4.13 are read again |
| [delivery.md](delivery.md) | **[r2] Two parts (section 6.1 here).** From the hand on (B1 to B7, the states, rows 7 to 25): the keeper is the data service; B3's "the side where the object lives" becomes that; row 17a and its lines in section 7 go; section 9's close of a dead generation is an order of section 6.2 here. Up to the hand (rows 1 to 6c, sections 4.1, 4.2 and 6, the actor S, `input_lost`, "no row yet"): written again together with inputs.md 1.1 and 1.6, as one task. Its section 11 loses resending (U10) |
| [chat.md](chat.md) | 3.1: a message's `pos` is given when it is written; the ordering machine, the unplaced tail and "an order row whose message is not here" go. 3.3: the page machine on a read goes. Section 4: cursors lose the epoch and the tail's phases; `recipient_side` goes |
| [permissions.md](permissions.md) | **Section 2 (U7): `user` is bound to the page's session and nothing else; rule 10 names the password.** The 15 rows of 11.1 go, **and W19 to W21 and W31 (U10)**. Sections 3 and 5 become "writes" without "on the page machine" and "on a team's machine". Section 2: the user's bindings lose the page machine; `peer` becomes the link's principal, which carries an agent's and a sidecar's requests. **Section 1 says whom the data trusts (U9): every joined machine.** X5 becomes part of the writing unit; X12 becomes "a manager is started for each open project on its machine"; X6, X8 and X25 name the link. **[r4] X1 and X12 get "its machine is `active`"; W7 says what removing and joining write (section 6.5 here).** New rows: the link's `hello`; a kept command's apply and its outcome; the orders of 6.2; the reads of 6.3; the backup; the restore |
| [runtime.md](runtime.md) | Section 1's table: the three services. 4.1 (U7): the two rows of the user's tokens become one, the page's session; `WORKRIVER_USER` goes; the peer token's row; "the user writes on the page machine only" (runtime.md:175-177) becomes "the user acts on the page". 4.2 by section 4 here, **with U9's statement of trust**. Section 3: the output's second home. Section 10 by questions 7 and 13. Section 12: the consumer and the dispatch are the data service's, the runtime is behind the link; 12.8's methods by 6.2 here; the two units of a manager's notice go |
| [sidecar.md](sidecar.md) | 3.5: one position per agent. 2.7: the consumer's timer is armed from the time the machine reports left (section 6.2 here); nothing else of 2.7. Section 7: reads by section 8 here, a row named by its file and `seq`; `head` ends at the machine service. 4.1: "never synced" becomes "its mapped rows are sent, `raw` never". Its sections 2, 4, 5 and 6 and every frame: unchanged |
| [page.md](page.md) | 6.2 (the machines): "cut off", by section 8.3 here; a command that could not be applied; a reference whose text was not in the backup. **21.2 rule 2 written again from section 4.1 here (U7)**: sign-in by password, stored sessions, what carries the session and the guard that goes with it; "where the page is reached from" stays. **21.2 rule 4 (U8)**: only chat and output are paged. Section 14 and 21.3: the reads of an agent's output; the lists returned whole |
| [client.md](client.md) | Section 3 (U7): of its three commands, `open --print` goes and the client signs nobody in; `status` and starting the service are read again, since the service may be on another computer, where the client opens the forward itself (question 5). Its rule on navigations loses the sign-in path |
| [perf.md](perf.md) | Items 8, 10 and 14 "across machines" are measured across the link. Section 4 by section 14 here. Items 1 to 7, 9, 11 to 13 and 15 are measured once more with the application on another computer than the page service (OPEN 4) |
| [code.md](code.md) | **4.6 (U8): paged reads are chat's and the output's only; the tail read and its ceiling go (U10).** 4.2: the store's row. 4.3: `sync` and `link` go, the link and the machine service's assembly come; `projects` loses `hub`. 4.5: `Side` goes from the unit; a port says a machine as a named field |
| [changes.md](changes.md) | One entry: this revision |

## 13. The order of work

Every step is one or more merges that leave the whole suite green. Steps 1 to 7 run on one
machine and need no second one; a link over ssh comes only at step 8.

| Step | Does | Green because |
|---|---|---|
| 0 | The files of section 12 are revised, each as a design task with its review. **Before any code** | No code changes |
| 1 | **Facts out of `owner`.** The columns of section 10 row f are added and every reader uses them. `owner` is still written | Additive |
| 2 | **One writer in chat.** `pos` at the post; the ordering machine, the derived tables, the page machine on reads and the epoch go | Chat's tests are rewritten in the same merge; 11.2 has which. **[r2]** The long backlog's page-by-page test stays, on `pos` |
| 3 | **One keeper.** A thing and its delivery in one unit; `delivery_seen` goes; a manager's notice is one unit; `agent_position` is one row per agent | **[r2]** The transitions from the hand on do not change, and the delivery table's tests hold them. The tests of arrival (order, the gate, a take-back read first) are rewritten in this merge, from the revised delivery.md and inputs.md |
| 4 | **The store without streams.** `write` takes no stream; packets, apply, the whole content, the ownership check and the key rule go; `Side` goes from the unit; the capture stays for the notice | **[r2] One merge across the workspace, not the store alone.** Steps 1 to 3 remove what *reads* streams and sides; every write still *names* a side (`write(&Side::…)`: `projects` 16 lines, `work` 15, `dev` 15, `delivery` 6, `agents` 6, `access` 7, `merges` 4, and the tests). Changing the signature and every caller is one mechanical change; it cannot be split and stay compiling |
| 5 | **The seam as orders and reports**, with the link as a channel in one process; the machine service assembled from `agents/sidecars/` | The process tests and the sidecar tests run as they are: one machine, one process |
| 6 | **The output at the data service**: the second file, the sending, the page's reads | One machine |
| 7 | **An agent's commands through the machine service**: the table, "kept", the late refusal | One machine; "cut off" is tested by holding the channel shut |
| 8 | **The link over ssh**: `workriver link`, `hello`, the installation, a machine joined by the user; the cases of sections 9.1 and 9.2 for real, in perf.md's two environments | Two data directories through `ssh localhost` |
| 9 | **Running it**: a manager on its project's machine; the backup and the restore; starting with the machine; the client's forward | — |
| — | **Sign-in by password (U7)**: a step of its own, on one machine, depending on none of 1 to 9. Wanted before step 8, since from then on the page is usually reached from another computer | It replaces its own tests in its own merge |
| — | **[r2] Lists returned whole (U8)**: a step of its own, **after step 2**. Both remove an epoch: this one the reading's, step 2 the chat cursor's. Taken first, it would leave chat's cursor without what it still uses; taken after, it touches no paged read. It leaves the output's read alone until step 6 changes its position | The same |
| — | **[r2] (user, U10) The merge queue and resending deleted**: one merge each, at any time before step 4, depending on nothing here. Tables are still changed in place at version 1 (data.md:285-287), so no migration | Each removes its own tests |
| 10 | Acceptance: sections 9.3 and 9.4 for real, and the numbers of section 14 | — |

**What it does to what was planned or is paused.**

| | Effect |
|---|---|
| N5 (the connection, the exchange, fetching, registering machines) | Replaced by steps 5 to 8. Of its acceptance, what stays: a link's abnormal ends, a wrong target at joining, real git for a merge, one connection under load. What goes: everything about packets and whole contents |
| N6 (offline, supersede, split, changing the page machine, upgrade) | Offline is sections 9.1 and 9.2. Supersede and split stay as they are: they are `work`'s, and superseding is still how an intent leaves a machine that does not come back. Changing the page machine goes; section 9.4 is in its place. Upgrade is question 13's rule |
| The paused slice A2 of N4 (`inputs`) | **Should not go on as briefed.** Its brief builds the counter's `ord`, the arrival in order, the receipts and the take-back request (page.md 21.3, row A2), which rest on inputs.md 1.1 and 1.6. It resumes from the revised inputs.md, after step 3 is designed. What of it is unaffected: the post, an approval made, settled and gone, a sweep's receipt |
| The paused fifth commit of N2.4 (the Codex adapter) | **Not affected.** The sidecar, its protocol, its file and its adapter are not changed by anything here (section 5.3). It can go on whenever the machine is free |
| N4's slices already merged | The page and its API keep their shapes. What they lose in steps 2 to 4: the page machine on chat's reads, the epoch in a chat position |

## 14. One-way doors, and what must be measured

**One-way doors of this design.** Two-way: the two files as two, who opens the link, the
bounds, a table's columns and its physical key. **[r2]** The frames after the first are
two-way only because door 3 holds: both ends of a link are of one version, so a frame's
name is never read by another version. Revision 1 called all frames two-way, which door 3
itself contradicted.


| # | The decision | Why it cannot be undone cheaply |
|---|---|---|
| 1 | **One writer: no `owner`, and no key that contains it** (S1) | Going back to several writers means every table, key and port again. This is the door the user's decision U1 opens |
| 2 | **The machine service decides nothing** (S2) | Once a rule runs on a machine it needs rows there |
| 3 | **A link's first frame and its refusal** are read by every later version of both ends, as a sidecar's are (sidecar.md 3.2): the versions, the machine, the installation; and what a refused machine does | The older end cannot be changed afterwards |
| 4 | **A command is a row with a number before it is sent, and its position moves in the unit that applies it** (S3) | It is what "kept" and "not twice" mean |
| 5 | **[r2] The output's rows belong to the data service; a row is named by its agent, its file and its `seq`, and a reader's position by the file's order and a `seq`; `raw` stays with the file** (U4, U5, S8). The table's physical key is not the door; the name readers hold is | The page, `agent read` and every stored reference to a row are built on the name |
| 6 | *(Dropped in revision 2. "A request over a link is never the user's" was written as a security rule. Since U7 the user has no token, so nothing that travels a link could be the user's, and since U9 a joined machine is trusted: a check for it would defend only against workriver's own code. It is a fact, not a door. The number is kept so that the others do not move)* | — |
| 7 | **[r3] An installation has an id; a restore makes a new one; what a machine keeps is kept under the installation it joined** (S8, S9) | Stored on every machine, and it is what makes a restore resume nothing |
| 9 **[r2]** | **Every joined machine is trusted as an administrator of the data** (user, U9) | Restricting it later means a second login, a forced command and a machine's own key on every machine already joined |
| 10 **[r2]** | **A command's outcome is owed to its machine until the machine has stored it** | It is what "kept" promises its author |
| 8 | **The user is a session of the page, got by the password; no command line is the user** (asked with U7 and confirmed with it; question 16 **[r3]**) | Every user-only action is then built for the page alone |

**OPEN: numbers nobody has, each with how to get it.** None is relied on above.

| # | The number | How to measure it |
|---|---|---|
| 1 | Bytes over the link per agent-hour | On a real Codex session doing ordinary work: per hour, the sum of the lengths of `body` over the rows of its file, by `kind`, `raw` left out; and the bytes counted at the link with its framing. Reported with the session's count of turns and tool calls |
| 2 | What `delta` rows add at the data service | The same run: the sum with and without rows of kind `delta`. It decides section 8.2's last row |
| 3 | One connection for sidecar frames, commands and output under a backlog | A day's output held back on a machine, then the link opened while a close and a command are given: the time from the close's commit to its `ask` at the sidecar. It replaces perf.md items 21 and 22 |
| 4 | **The page's reads against perf.md's tiers when the application is on another computer.** Today the page is on `127.0.0.1`; with the page service on the always-on machine every request of the application crosses a network. Items 1 to 7, 9, 11 to 13 and 15 were set for one machine | N4's scripts against a page service reached through an ssh forward: once on a real remote, once on one machine with a fixed added delay. Reported per item with the count of requests the view makes, so a miss says whether it is the link or the count |
| 5 | *(Settled in section 6.2, revision 2: the deadline is the machine's, as sidecar.md 2.7 has it. The number is kept so that the others do not move)* | — |
| 6 | A continuous copy of the two files by an existing tool, in place of a scheduled backup | An evaluation: its licence and maintenance, what it needs of the one write connection, the restore time on the year set |
| 7 | *(Gone in revision 3: a restore brings back nothing of the machines' work, by S9. The number is kept)* | — |
| 8 | perf.md items 7, 8, 10 and 14 across the link. Derived, not measured: a message's mark changes after one round trip of the link (`more` down, `take` up), where the old path had the input pushed, handled and its row pulled back | perf.md's method, at step 8 |
| 9 | The link's hop when the machine opens it | sync.md's probe, opened from the other end |
| 10 | Which library signs in (U7) | Not a measurement: each candidate's licence, maintenance and size by decisions 72 and 73; whether its session store can sit behind a port; what it uses to carry the session |
| 11 **[r2] [r3]** | How often a backup holds a reference without its text (section 9.4), on real work | Under load: back up while agents write output; restore; count the references of the main file that do not resolve, against all |

## 15. PostgreSQL behind the data service (U6, open)

Nothing in sections 2 to 9 names SQLite but the two files and the backup. What a second
backend behind the same ports (decisions 67 and 70) would change:

| | SQLite, as designed here | With PostgreSQL |
|---|---|---|
| The parts, the link, the files on machines, the orders, the cases | — | **Unchanged.** They are above the ports |
| The two files (U5) | Two, so that output's writes do not wait on the main file's one write connection | One database; the output is a table. The reason for two is SQLite's. The output's port is its own for this |
| The change notice that says where | Read from the session's changeset in the store (11.2) | The one thing built on a SQLite mechanism. The adapter must report what its own unit changed, or read it from the database's change log. The largest item |
| A unit's closure may be run again (code.md 4.5) | Not needed by SQLite | Needed, and already the ports' rule |
| One process in front | Required by the storage: SQLite has one writer | Not required by the storage. **Still required by S1 and by `agents`**: bindings, the one queue and the one consumer live in one process's memory. Two data-service processes are not designed |
| Backup and restore (9.4) | `workriver backup` | The database's own tools; the command covers the attachments only |
| Installing | Nothing beside workriver | A database server on the always-on machine, started before the service and upgraded by the user |
| Tables | Ordinary after door 1: no `owner`, no key rule, no ban on foreign keys | The same tables. This design makes a second backend smaller than revision 3.5 did |

The recommendation is the manager's and is not changed by this design: SQLite now. What
this design adds to the answer: after it, the storage is one process's ordinary tables, so
changing the backend later touches the adapters and the notice, and nothing of sections 2
to 9.

## 16. Questions for the user

Each can be answered in one line. The recommendation is first.

1. **[r2] While a machine is cut off, nothing new reaches its agents; what they record is
   kept and sent later; what they try to read fails; agents on that machine do not reach
   each other meanwhile. Accept?** Recommended: yes. It is the price of one database. The
   alternative is the replication this replaces. (Revision 1 said they "finish the turn
   they are in"; that cannot be promised.)
2. **[r2] A command that was kept and is refused when it arrives: tell its agent by one
   system message; one that is recorded is not announced, and its result is read with
   `workriver kept`.** Recommended: yes.

3. **Can every machine open an ssh connection to the always-on machine?** Recommended
   design: yes, the machine opens the link. If the always-on machine is the one that cannot
   be reached (a home computer, with team machines elsewhere), say so: the link is then
   opened from its side.
4. **Which machine runs a project's manager?** Recommended: a field of the project, the
   always-on machine unless the user says another.
5. **The page from another computer: through an ssh forward of the page service's port, as
   decided for a remote browser; the client opens that forward itself.** Recommended: yes.
6. **How long does a sign-in last without being used?** Recommended: 30 days; it also ends
   at a sign-out and when the password changes. It no longer ends at a restart (U7).
7. **The service on the always-on machine starts with that machine. May the core's brew
   package declare it as a service the user turns on once (`brew services start`)?**
   Recommended: yes. workriver itself still installs nothing.
8. **How often is the backup taken, and where to?** Recommended: every hour, to a
   directory the user names, by the user's own schedule. What the user typed on the page
   since the last one is what a lost machine costs. **[r4]** A backup can also lack the
   full text of an approval recorded before it, with no bound on how long before, when
   output was behind.
9. **A harness's frame as received (`raw`) stays on the agent's machine and is not copied
   to the data service: it is shown only while that machine is reachable.** Recommended:
   yes. Copying it doubles what crosses the link.
10. **Streamed pieces of output (`delta`) are kept at the data service until their size is
    measured.** Recommended: yes.
11. **SQLite now, PostgreSQL when there are several users or the cloud** (U6).
    Recommended: yes; section 15 has what the change would then touch.
12. **An attachment's bytes are kept at the data service, not on the machine that
    uploaded them.** Recommended: yes, for the reason the user gave for the output.
13. **A machine whose version differs from the data service's is refused the link until it
    is upgraded; what it kept under the old version is refused when it returns, and its
    agents are told.** Recommended: yes for the first version. So the always-on machine is
    upgraded first, then each machine while it is quiet.

14. **[r3] [r4] If the always-on machine is lost and its data restored from a backup,
    nothing is resumed: everything recorded since the backup is lost; every agent is
    closed; every machine is joined again by you, and before joining you end what still
    runs there from before, which the page does not list; teams are started again; the
    password is set again; an approval in the backup may lack its full text. Code already
    committed on the machines is untouched. Accept?** Recommended: yes. The alternative
    is to match what still runs against the older data, which three reviews showed has no
    simple form. **[r5]** Joining a machine starts no team and no manager by itself: you
    start each again. Moving the always-on machine on purpose is not this, and loses
    nothing as long as no agent runs on that machine itself and no repository is a local
    path on it outside the directory you copy.
15. **[r2] An agent on the always-on machine cannot record anything while workriver is
    stopped there (an upgrade): its commands fail, they are not kept.** Recommended:
    accept; it is what one machine does today. Keeping them would need the command line
    to write the table itself.

16. **[r3] Every action only the user may take is on the page, and no `workriver`
    command acts as the user, on any machine.** It came with the sign-in decision and is
    asked here by itself. Recommended: yes: with the user's token gone, a command line
    that acted as the user would need a credential of its own again.

Decided since revision 1 and no longer asked: whom the data trusts (U9).