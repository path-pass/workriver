# next: one database behind one data service

This file replaces "a database on every machine, joined by sync" ([data.md](data.md)
sections 1, 2 and 5; the former sync.md whole) with one database on one machine that is
always on. The other files are written to agree with it; where one differs from this one,
this one holds. The main document is
[README.md](README.md).

Three marks say whose a statement is:

- **(user)**: a decision of the user, quoted in section 1.
- **(manager)**: the manager's, told to the user and not the user's own words. Section 12
  lists those still open.
- **(designer)**: what this file adds beyond both.

## 1. The user's decisions

All of 2026-12-06. The words are the user's; the right column is what they decide here.

| # | The user | What it decides |
|---|---|---|
| U1 | «要做的是页面机器和数据库解绑»; «除非不放页面机器，放到远程的永远在线的机器，数据库不和页面机器绑定» | The database is on one machine that is always on, not on the machine that shows the page |
| U2 | «页面服务 提供api 单一 / 数据服务提供单一的数据库交互 单一 / 机器服务 提供和sidecar的交互以及和数据服务的交互 每台机器都有 / 应用程序提供ui 和页面服务交互» | Four parts: the application, one page service, one data service, a machine service on every machine |
| U3 | «团队机器检测到连不上的时候先临时存在本地呢？»; of the behaviour while cut off «可以。 机器服务要有断线后的重试连接（heartbeat»; «断线时 agent 的写命令是暂存后补送» | **Changed for deliveries by decision 174 (2026-12-07)**: what a sidecar was given before the cut goes on from its file and is stated when the machine is back; a stop, a close and a take-back do not arrive meanwhile. Nothing else of it changes. It was: A machine that cannot reach the data service keeps what its agents write and sends it later; reads fail meanwhile; nothing new arrives. The machine service finds a lost connection by a heartbeat and keeps trying |
| U4 | Of output fetched from its machine: «会增加延迟，且 全责不清晰» | An agent's output belongs to the data service. The machine service only sends it |
| U5 | «2个文件» | Two SQLite files at the data service: the main data, and the agents' output |
| U6 | «可以；但是禁止sql分散到各处»; «b»; «a» | SQLite only; nothing is reserved for PostgreSQL. All SQL is in one store package: the binary's module tree `store/`, not a crate of its own. No other module or crate holds a line of it. Asked whether that takes in a sidecar's own output file: «a», its SQL stays in the sidecar's package |
| U7 | «我的意思是不需要现在的token了，直接和web的账号密码登录 不是都交给库做了？»; «行»; «不需要。 密码重置main切换后在考虑，现在登录机器做» | The user signs in to the page with an account and a password, through a ready-made library. A sign-in ends after 30 days without use, at a sign-out and when the password changes; not at a restart. The command line carries nothing of the user's. A password is reset on the always-on machine for now |
| U8 | «有上限不分页， 聊天 agent输出分页» | A list with a natural bound is returned whole. Only chat and an agent's output are read in pages |
| U9 | «承认每台加入的机器都被当作数据的管理员来信任。» | Every joined machine is trusted as an administrator of the data. Its ssh login is not restricted |
| U10 | «删掉» | The merge queue and resending, built and not offered, are deleted, code and tables |
| U11 | «以后不需要追加防自己内部代码的 过度防御» | No defence is added whose only adversary is another module of this codebase |
| U12 | «网络层还是ssh，协议层是http»; «可以»; of a sidecar's notifications going up the same WebSocket «可以» | Between a machine service and the data service the network is ssh and the protocol is HTTP under `/api/v1/`: what is asked and answered goes by HTTP; what has no answer, in either direction, and the heartbeat go by one WebSocket under the same prefix |
| U13 | «机器服务和数据服务通过API兼容»; «主进程和数据服务的兼容性 … 通过API，API兼容就可以了吧？» | What must agree between the two is the API, not the program's version. It is kept compatible the ordinary way: one version prefix, additions only, unknown fields ignored, a deprecated API kept for a time, backward compatible after the cutover to main |
| U14 | «页面服务和数据服务先放在一起，机器服务独立出去» | The page service and the data service are two modules of one process for now. The machine service is a process of its own on every machine, the always-on one and a machine used alone included |
| U15 | «现在的方式先不改。… 机器服务重启的时候和sidecar一起重启»; «第三点理解对。 main切换以后再考虑之前的通过api链接»; of who ends the sidecars of before «b» | **Changed by decision 170 (2026-12-07) in what travels**: the connection and how it is made stay; (the designer's:) a delivery goes down as `give` and comes back as `entry` ([delivery.md](delivery.md) section 6). It was: How a sidecar and its machine service talk stays as built. When the machine service restarts, for any reason, its sidecars restart with it and resume their sessions: the restarted machine service ends the sidecars of before itself. Any other sidecar that holds its lock is still ended by the user's sweep alone. Turning that connection into an API is considered after the cutover to main |
| U16 | On the read of a dead sidecar's file and on "generation" (the user repeated both points and went on) | **Changed by decisions 170 and 172 (2026-12-07)**: the next start of the agent reads the entries of the agent's file and states what a dead start left of them; a message waiting is the agent's and goes on; nothing is ended at the death. The data service and the machine service still read nothing of that file for a delivery, leftover processes are still found by the marker, and "generation" has no rules of its own. It was: Nothing is judged from the rows a dead start wrote in the agent's file: not what became of a thing handed to it, not which processes it left. The file is the agent's: rows not yet sent are sent, and the next start goes on writing it. `harness.json` and `launch.json` are records of processes and are read as before. Asked whether the sweep before a spawn still reads a dead start's tool rows: «b», it does not. A sidecar that died is replaced by a new one that resumes the session; messages still waiting are handed to it as usual; the one message that was being handed at the death ends `unknown` and its sender is told. "Generation" is no concept with rules of its own; only the number of each start remains |
| U17 | «EC2 常开。 mac可以连进去»; «直接下载二进制，用systemd» | The always-on machine is a Linux EC2 instance. The machines open the connection to it. workriver there is a downloaded binary run by systemd (L7). workriver installs nothing by itself: the user pastes the command that runs the package's script (the page gives it for every other machine), without sudo and into their own directories (section 10; confirmed 2026-12-29) |
| U18 | «workriver使用的文件目录的path需要能自定义»; «够了» | One data directory is the default for everything; two places can be set on their own, the database and the repositories with their worktrees; in a configuration file |
| U19 | «备份先不做» | **Changed by the user's yes to jobs (2027-01-02)**: workriver makes a backup to a folder, when the user has set it up ([runtime.md](runtime.md) 6.2). What stays: workriver restores none in this version, and makes none before the step that brings a file to a newer schema ([data.md](data.md) section 5). Before an upgrade with such a step the installer gives the user the commands for a copy of their own, and a skill goes back with it, on one computer only (section 10) |
| U20 | «客户端只是窗口。 设定里面可以设置页面服务的URL» | The client is a window: its settings hold the page service's URL, and it runs no workriver command |
| U21 | «先这样吧» | A change notice carries only the kind of what changed. Each view that cares reads again |
| U22 | «问题9我的意思是这一版可以»; «可以»; «可以» | For this version a harness's frame as received (`raw`) stays on the agent's machine; streamed pieces (`delta`) are all kept at the data service; an attachment's bytes are kept at the data service |
| U23 | «默认常开机器»; «不成立。本身repo默认通过远程交换，intent设计上也是同一个repo可以分散在不同的机器» | **Changed by decision 185 (2026-12-07) in where it is held**: the machine is a field of the manager's own row, not of the project; a project is on no machine. The default and the rest stand. It was: The machine of a project's manager is a field of the project, the always-on machine by default. It does not decide where a repository lives: repositories are exchanged through their remote, and one repository's work can be on several machines |
| U24 | «实际工作机器上，ssh和harness使用的认证有效期是20小时，每20小时需要人进行一次认证»; of a reminder before it expires, no: «可以 我只需要知道有问题，需要我自己去处理认证» | A fact of the working machines: the authentication ssh and the harness use lasts 20 hours and a person renews it. workriver reminds of nothing beforehand and does not authenticate; it shows that there is a problem, and the user deals with it |
| U25 | «现在的构成是 页面在远程，应用程序在mac，mac到远程的那台机器的ssh的认证本身也会20小时过期»; «a» | The ssh forward from the user's computer to the page service is opened by the user. The client says in its own text when it cannot reach the page service. While the page is loaded it says so in its own bar and neither replaces nor reloads the page, which recovers by itself; when the page did not load, it tries again by itself and loads the page when the page service answers |
| U26 | «可以»; «"已认证，继续" -》 下一条消息就能直接回复吧？»; of the idle reminder while it is expired «a»; of one success clearing it on all the agents there «a» | **Changed by decisions 177 and 182 (2026-12-07)**: an expired sign-in falls under the one rule for a harness that cannot be used now ([delivery.md](delivery.md) section 5), and while a message is to do the sidecar tries once a minute. (The manager's readings, told to the user:) the message whose turn failed so is to do again; the fact is ended by the agent's own sidecar alone, and no longer on every agent there by one agent's success. The "needs you" line, no message to the teamlead, and no idle reminder stand. Claude recognizes an expired or missing login only before model output ([sidecar.md](sidecar.md) 5B.4). It was: When a harness's sign-in has expired, a turn that fails for it leaves its agent `idle`, with the fact beside it that its sign-in expired, since when. There is no control: after authenticating, the next thing handed to the agent is tried as usual, and the fact is cleared on every agent of that machine and harness, closed ones too, when a turn of any of them next ends normally. While the fact is set the agent gets no idle reminder, as when its quota is used up. One line per machine and harness under "needs you" while an agent there, not closed, carries the fact. An error not recognized as that stays an ordinary failed turn |

The user also confirmed that the machines can open ssh to the always-on machine, between
the two remote ones included.

## 2. The base rules

Each says what a part is or what can be known. Sections 3 to 9 follow from them.

| # | Base rule | From |
|---|---|---|
| **S1** | **One data service holds every record and runs every rule.** It alone opens the two files, and all SQL is in the store package (U6). Authorization, what a command may do, who gets a message, every state of a delivery, every reaction: there and nowhere else | U1, U2, U5, U6 |
| **S2** | **A machine service is what can touch things on its machine, and holds no record of the product.** It is a process of its own. It starts and ends processes, holds its sidecars' connections, reads the agents' files and the checkouts. It decides nothing: it authorizes nobody and keeps no state of a task, a message or a delivery. **Its sidecars live and end with it** | U2, U14, U15. It passes a `give` on to its sidecar or drops it; a close of a start whose sidecar is dead is its own to carry out ([delivery.md](delivery.md) R8) |
| **S3** | **What a machine tells is one of three things.** **An event** cannot be read again: it is a row of a file on that machine before it is sent, it is sent in the file's order, and the data service keeps how far it has applied that file, in the unit that applies it. **A snapshot** says how things are now: it belongs to the connection it came on and is never replayed. **An observation** can be made again: it is written nowhere and made again. **The machine service is itself a teller**, of snapshots and observations of its own, beside what it passes on for its sidecars. What came of an order is none of the three: it is S4's report, by the order's id, as a sidecar's `entry` is by its delivery's | U3. All three are the sidecar's already: a notice "is an event row of the sidecar's file first" (sidecar.md 3.3); "`hello` is a snapshot and replay is history" (sidecar.md 3.5); a look at a process is made again (runtime.md 12.2) |
| **S4** | **What the data service wants done on a machine waits as rows of the database.** It is given on that machine's connection only, after its commit, and again at every connection while it is owed; the machine acts once per id and reports what came of it | [delivery.md](delivery.md) R2 and R3, said of the machine service |
| **S5** | **A machine that is cut off is one about which nothing new is known, and to which nothing can be given.** No command of an agent takes effect locally. What a sidecar was given before goes on from its file (decision 174). A lost connection records one thing only: the bindings it carried are gone. No other row changes | U3. A lost connection is never "dead" ([sidecar.md](sidecar.md) 2.5) |
| **S6** | **A read is answered by whoever holds what is read.** Records, output and a line's code (its copy, [machines.md](machines.md) section 5): the data service. What exists only on a machine (a harness's frame as received, its processes, its load): that machine, and not at all while it is cut off | U4, U22 |
| **S7** | **The page service holds no record.** It turns a request of the application into calls of the data service and tells the application the kind of what changed. Any number of applications may be open | U2, U21 |
| **S8** | **Whatever can be made again has an identity made with it, and what refers to it names that identity.** A number counts only beside the identity it counts in. An agent's file, a connection, a start of an agent and a start of a machine service can each be made again. **A row written on a machine says who wrote it by such an identity, not by a credential**: a credential ends, what was written stays written | The rule for a file ("a position is a position in one file", sidecar.md 3.5) and for a connection ("never reused in the life of the daemon", runtime.md 12.1), carried to the output's rows and to a machine's connection |
| **S9** | **A machine service and the data service meet through one API and no other way.** What must agree is the API | U12, U13, U14 |

**What S1 removes.** Every row has one writer, so "who may write this row" is no longer
a property of the row: `owner`, the two kinds of stream, packets, the whole content, the
page machine and its number, the side that keeps a delivery, a channel's ordering machine
and the predicate "project state is current" have nothing left to say.

**What U15 and U16 remove.** A sidecar never outlives its machine service and is never
served by another version of it. So **between a sidecar and its machine service** there is
nothing between versions (`hello.carries`, the modes of `refused.then`, lenient decoding,
frames frozen as a wire format) and no rules of a generation. Two sentences are left: **a
sidecar that died is replaced by a new start, and an old one that appears is refused; an
entry belongs to the agent** ([delivery.md](delivery.md) R7).

**A sidecar's frame that travels on to the data service is under `/api/v1/` and belongs
to that API** (U13): a field that is not known is ignored, and every other difference of
builds is a new protocol number, refused at `hello` (its number is read before the rest of
it, so the refusal holds whatever else of `hello` changed); a frame that does not decode is a
program error that ends its connection ([sidecar.md](sidecar.md) 3.2). A machine and the
data service can be of different versions, and these frames are what they exchange. A
delivery's outer part, `{id, kind, what, order_no, no, void, begun}`, is fixed, so a
sidecar can always read its id and state it: when `what` does not read, or is of a kind it
does not know, it is stated ended `not_done`, `cannot_read`, as any other (a kind it knows
has its entry made and ended so; one it does not know makes no entry).

## 3. The parts

```mermaid
flowchart TB
  app["Application: a browser, or the client (a window with a URL)"] -- "HTTP + change notices" --> page

  subgraph on["The always-on machine"]
    direction TB
    subgraph proc["One process"]
      direction TB
      page["Page service"] --> data["Data service: every rule, all SQL"]
      data --> main[("main data")]
      data --> out[("agents' output")]
    end
    msA["Machine service: its own process"]
    msA == "/api/v1: HTTP asked and answered; one WebSocket for the rest" ==> data
  end

  subgraph b["Any other machine"]
    direction TB
    msB["Machine service: its own process"] --> jB[("its own record, the commands it keeps")]
    scB["Sidecar"] == "as built" ==> msB
    scB --> fB[("the agent's file")]
    scB -- pipe --> agB["Agent"]
    agB -. "workriver commands" .-> msB
    msB -. "reads" .-> fB
  end

  msB == "/api/v1 through ssh" ==> data
```

| Part | How many | Owns | Does not own |
|---|---|---|---|
| **Data service** | One | The two files; the attachments' bytes beside them (U22). Every table of [data.md](data.md) section 6 and every rule | A process on any machine; a connection to a sidecar; a file of an agent |
| **Page service** | One, in the data service's process (U14) | The listener the application reaches; sign-in; the subscribers of change notices; the static files | Any record. The account and the sessions are rows of the main file |
| **Machine service** | One per machine that runs agents, always its own process (U14) | Its sidecars and their connections; each agent's directory; its own record (its acts, the commands it keeps from L3); the checkouts; the listener on `127.0.0.1` that agents' commands and sidecars reach | Any table of data.md section 6 |
| **Sidecar** | One per start of an agent | As now ([sidecar.md](sidecar.md)): the harness, the agent's file | — |
| **Application** | Any number | A window | Data, and any rule |

- **The always-on machine** is the machine the data service runs on. "Page machine" stops
  being a term: nothing is decided by which computer shows the page.
- **There is one way to connect** (S9). On the always-on machine, and on a machine used
  alone, the machine service is the same process as anywhere and reaches the data service
  through the same API. Nothing is special to "local". So when the data service restarts,
  the machine service beside it lives on. From L3 it keeps commands like any other.
- **The machine service is to the data service what a sidecar is to its machine
  service**: it reports from a file by a position, it is given work after the commit, and
  it acts once per id.

## 4. The connections

| Connection | Who opens it | What travels | How the caller is known | When it drops |
|---|---|---|---|---|
| Application → page service | The application | Requests; change notices | A session, got with the account's password (section 4.2). The client is given the URL in its settings (U20) | The user's computer reaches the page service through an ssh forward the user opens (U25). When the page service cannot be reached while the page is loaded, the client says so in its own bar and neither replaces nor reloads the page, which recovers by itself ([page.md](page.md) section 11). When the page did not load (at the start, or a load that failed), the client shows its settings with that sentence and loads the page when the page service answers. It holds nothing, so nothing is lost; its session is still good |
| Page service → data service | — | Function calls in one process | The page service passes the caller's session or token; the data service's entry turns it into a principal | — |
| Machine service → data service | The machine service (U17) | Section 4.1 | The machine's id, which the user gives it at the join (S8). It is not a secret: under U9 nothing here guards against a machine, and the socket file is in the account's private directory | Section 5.3 |
| Sidecar → machine service | The sidecar | The frames of sidecar.md section 3, as built (U15) | Its token, as built. The machine service passes it to the data service, which decides | The sidecar tries again, as built |
| Agent's command line → machine service | The command | A request | The agent's token. Only a forwarded read passes it on. A kept write names the agent and start from its row | Section 7 |

**Whom the data trusts (user, U9).** A joined machine means the account workriver runs
under there, and so every process of that account. An ssh login on the always-on machine
is a terminal there. Joining a machine is therefore the user's act and a grant of
everything. An agent's token still says which agent it is, and the entry authorizes it as
that agent; that is a rule for agents that follow the rules, "not a guard against a
process of the same account" ([runtime.md](runtime.md) 4.1).

### 4.1 The API between a machine service and the data service (U12, U13)

- **The data service listens on the socket file `<data>/api.sock`.** The machine
  service on that computer connects directly. L7 forwards a private socket file
  over ssh from each other machine (machines.md 3.1). Both use the same HTTP.
- **What is asked and answered goes by HTTP; what has no answer, in either direction,
  and the heartbeat go by the one WebSocket.** Both are under `/api/v1/`.
- **By HTTP**, from the machine: an agent's command, a page of output, the result of an
  order, an answer to a read. The result of an order names the machine, command
  table and order. For the user's itemised sweep only, the reply must also
  match the current binding's request id. Other order results belong to no connection.
  A read answer or the reason it failed goes to `/api/v1/processes` with the machine,
  command table and a request id unique across restarts. The data service checks
  the reader's right before it asks. Each answer names its kind.
  Each binding allows 16 unanswered reads. This is a design choice to limit
  how many blocking threads one machine can hold. A further read fails
  immediately with 503 `machine.read_failed`. An admitted read can wait
  until the link ends. The machine retries a transient failure
  with the same backoff as an order result until confirmation or a change of link.
  A permanent refusal of the body goes back as a small failure for the same read.
  Losing the link fails its outstanding reads.
  An answer about programs goes to `/api/v1/harnesses` with the same
  machine and command table headers. The body names the machine, the
  request and each selected program with its path and version or a reason.
  Only the latest request on that binding can be confirmed. A repeated
  report gives no second answer. The caller waits at most 30 seconds.
- **By the WebSocket**, which the machine service opens. Down: orders, frames for a
  sidecar, requests for a read. Up, three kinds: a sidecar's frames (`hello`, `entry`, its
  notices), which are notifications on one ordered connection (sidecar.md 3.1); **that a
  sidecar's connection to the machine service ended; and the machine service's
  observation of a start** (section 5.2). Its heartbeat is the protocol's own ping and
  pong. At `/api/v1/machine` the request names the machine in `x-workriver-machine`.
  Its first text frame (M1) carries the same id, the identity of this start of the machine
  service, its version if supplied (display only), its command table's identity, the starts of before whose sidecar it could not end
  (section 5.3) and each agent's highest start acted on. Accepting a launch alone is no
  act. At M1 and on a launch report the data service checks for a missing agent
  or a higher start number (machines.md 7.3). Either pauses writes of work and
  leaves the connection in place. Only a whole opening that passes the checks
  replaces a bound connection. Once the opening has committed and the
  connection is bound, the first text frame back is `"opened"` (machines.md 3.4).
  A machine id absent from the records is refused at upgrade. At most four
  upgrades wait for M1. To make room, the data service ends the oldest opening
  still waiting, whatever machine it names. M1 must arrive
  whole within 30 seconds of accept, even if pongs keep coming. Only a rejected
  opening for an active registered machine leaves a refusal on its card,
  kept apart from the last command order error (machines.md 3.3).
  Before a sidecar's local upgrade the machine service posts its token, the
  machine id and the local connection number to `/api/v1/sidecar`. A change
  of link during the check prevents the upgrade. If the new link's sender
  is in place when the check returns, the machine service ends that number
  over the new link. If the data service accepts
  the check on the new link before the machine can report the disconnect,
  the old number may occupy a slot until that link ends. This does not block
  the retry, which uses a fresh number. The token names the agent and start
  for every frame, including `hello`.
  A rejected credential gets 401. No link
  or no complete answer within 10 seconds gets 503. The number and caller
  stay together until that sidecar disconnects or that link ends.
- **Everything the machine service sends up the WebSocket leaves it through one queue,
  in the order it happened there**: a sidecar's frame passed on, a connection's end, an
  observation made. The data service handles them one at a time in that order. This is
  what keeps "an observation and the write that follows it are one handling, and a
  `hello` cannot come between them" (runtime.md 12.2) true across two processes: a
  `hello` that reached the machine service before the look is before the observation on
  the wire, and the look then saw the connection; one that reached it after is after.
- **Compatibility is the API's, the ordinary way**: one version prefix; additions only;
  a field that is not known is ignored; a deprecated API is kept for a time; backward
  compatible from the cutover to main. A machine and the data service of different
  program versions work together, and each machine is upgraded when the user chooses.
  M1 and its confirmation are part of that first version. Nothing is
  negotiated and no version is refused.
- **Heartbeat and reconnect** **(manager: first values)**: a ping every 10 s; the
  connection is lost after 30 s of silence, on either side. A byte received counts
  even before its frame is complete. A write ends the link if no byte of it goes
  out for 30 s. Each service reads while a write waits and writes while a read
  waits for room in the consumer's queue. The reader's wait for room does not
  count as silence from its peer. The machine service tries
  again from 1 s, doubling to 30 s, and never gives up. The one retry rule: at each failure the wait doubles up to its bound, and starts again from the first only if what failed had lived longer than the bound (`workriver-sidecar`'s `backoff`). A manager or a teamlead that ends by itself is started again by the same waits, with a longer time to have lived ([runtime.md](runtime.md) section 7).

Nothing above is a second mechanism for "not twice": a request sent again is answered as
the first was (section 5).

### 4.2 Sign-in (U7)

**The user is whoever holds a session of the page; a session is got with the account's
password and no other way.** The user has no token.

| | Is |
|---|---|
| Where sign-in lives | The page service: the form, the check of the password, the session. The manager chose the RustCrypto argon2 library for passwords and the service’s own session rows ([data.md](data.md) 6.1) |
| The account | One row of the main file: its name and the password's hash, made by the library. It is made, and its password set, by `workriver account password` **(manager)**, run by the user logged in to the always-on machine. The command asks the data service to do it, through its socket file (C3); it opens no file itself (S1) |
| A session | A row of the main file. It ends after 30 days without use, at a sign-out, and when the password changes. A restart ends none |
| The client | A window that loads the URL in its settings and shows the page's sign-in form, like a browser |
| The command line | Carries nothing of the user's, on any machine. Everything only the user may do is done on the page |
| A password reset | For now the same command, which asks for the new password on that terminal. It ends every session. A reset as a feature is considered after the cutover to main |

The same rule holds in the development and product builds. The public start tag
in development status identifies a start and grants no access.

**Account setup (manager).** Run `workriver account password NAME --data DIR` on
the always-on machine. Before asking for the password the command refuses an empty
name, a name of white space alone or one with a control character. Otherwise the
name is kept and compared exactly as typed, including case, spacing and Unicode
spelling. The user set no name rule. The command asks twice on the terminal with echo
off. It accepts no password argument, environment variable or pipe. It connects to
`DIR/api.sock` and reports the directory if no service is listening. Before writing
anything it checks that the connected peer runs under the command's own account.
It sends the name and password once as JSON to `POST /api/v1/account/password`.
The data service checks the name and the minimum password length. The minimum is
one constant, currently 15 characters. Its value awaits the user's decision. It computes Argon2id on a blocking thread before taking
the writer. The name cannot change. A successful change ends every session in the same
transaction. Each stream ends by the next 15-second check or before its next notice,
whichever comes first. The command reports the name and
whether it created the account or replaced its password. For a replacement it gives
the number of page sessions ended. If the name differs, the refusal shows the stored
name between « » so that spaces at either end are visible. The command gets no session.

**Session use (manager).** A browser sends its session in the Authorization header.
The browser sends no credential automatically, including to requests from a site
on another local port. On a page request, advance last use only if at least an
hour has passed. Check again in the transaction that advances it. Background reads
count. The check before reading a chat upload and the stream's own checks do not.
The service computes the cutoff on its clock in Rust. Last use must be strictly
later than that cutoff, including in the operation's own view or transaction.
An expired or ended session gives no access, even to a cached answer.

**Password sign-in** (the user, 2026-12-12, «a»). The page service accepts
`POST /api/sign-in` with JSON `{name, password}`. It rejects any other media type
before reading the body. A missing account, a different name and a wrong
password give the same 401. Hashing and verification share one permit. Only
the local password command waits for it. A busy sign-in returns 503 at once.
Anything that reaches the page's port can keep sign-in busy, but the password
command is never queued behind it, and stopping the flood is up to the machine
owner.
The service reads the account and verifies the password on a blocking thread
outside the writer. In one write transaction it checks that the hash is still
the one verified and inserts a fresh session. A concurrent password change
therefore either prevents the sign-in or ends the session it made.

### 4.3 Lists and change notices (U8, U21)

| | Is read |
|---|---|
| Intents, to-dos, lines, tasks, findings, agents, merge requests, machines | Whole, in one read, with all evidence, findings and notes for each task |
| A channel or a thread; an agent's output | In pages, after the last id the view has |

- **A change notice says only the kind of what changed.** A view that cares about that
  kind reads again: what only grows, after its last id; a bounded list, whole. A view
  reads at most once per 0.2 s **(manager: first value)**, the first time at once.
- **A position of a paged read names what it counts in** (S8). Chat: `pos`, which with
  one writer only grows. Output: the file and the `seq` in it (section 8.1).
- What goes: a notice's places and the reading of a write's changeset to find them, so
  the store captures nothing of a write; the signed positions of bounded lists, their
  key, `ranked_no` and a reading's epoch.

## 5. What a machine sends up

### 5.1 What the data service remembers of a machine

| What | Rule |
|---|---|
| The machine: id, name, `active` or `removed`, its version and connection time (machines.md 7.1) | Made by the user's act. Only an `active` machine is served |
| The start of its machine service that was last handled | S8; section 5.3 |
| How far its kept commands are applied, by table and `seq`, with the last command's mark and outcome | S3, S8, section 7 (L3) |
| Per agent, how far its sidecar's notices are applied: the file's identity and a `seq` | S3; sidecar.md 3.5, with one position per agent |
| Per agent, file and start, how far its output is stored | S3, S8. Kept in the output file, beside the rows it guards |
| What is owed to the machine | No table: read from the rows each time (S4) |

Which connection of a machine is the bound one is the process's own knowledge.

### 5.2 The three kinds (S3)

| What the machine tells | Kind | Where it is first | How "not twice" is held |
|---|---|---|---|
| A sidecar's notices | Event | The agent's file, written by the sidecar | The notices' position, and the sidecar's own cursor |
| The output: the rows of an agent's file, without `raw` | Event | The same file | The output position of that start |
| An agent's command | Event | The machine's command table | The commands' position |
| A sidecar's `hello`; **from the machine service itself, that a sidecar's connection to it ended** | Snapshot | Nowhere. It is of the WebSocket it came on, and ends with it | Never replayed |
| **From the machine service itself: a start looked at** (running, ended or not known; while it launches, the time left). The harnesses found | Observation | Nowhere | Reporting it twice changes nothing. It names the agent and the start, and one for a start the row has left changes nothing (runtime.md 12.3) |

What cannot be read again is a row first; what can, is not. What came of an order is
not in this table: the machine's record of its own acts holds the mark before the act and
the outcome beside it, and asked again by the order's id it answers from that record
(S4).

**The machine service looks without being asked.** Whoever answered "not known" owes the
next look (sidecar.md 2.6), and that is the machine service: when a child exits, a lock
is freed or its own timer comes due, it looks and sends the observation. The data service
asks for a look only where it has seen nothing: at a connection's opening. There is no
"look again" message and no timer of the data service for it.

### 5.3 One connection, by its identity (S8)

- **At most one WebSocket of a machine is bound on the link of section 4.1.** A new one from the same
  start ends the bound one, with everything an end does. Another start is
  refused while this one is bound. It tries again with the usual backoff.
- **What an end does**: the sidecar bindings that connection carried are gone
  (section 6.3). On its side the machine service closes its sidecars' connections and
  answers a sidecar's connect with 503 until it is connected again, which a sidecar
  already takes as "try again" ([sidecar.md](sidecar.md) 2.5). The harness runs on, and the
  sidecar's file records everything.
- **When it is back**: the data service asks the machine to look at each agent it does
  not show closed, then sends what is owed (S4). Sidecars connect again and are given
  `give` and `events {after}`. L2 adds output from its position and L3 sends
  kept commands in order.
- **During the pause of machines.md 7.3** the opening keeps the binding and
  identifies the exceptions. A changed start is held in memory with those exceptions
  even if the link is lost. The identity last handled stays in the database until
  the deaths and claims below can be recorded with the new identity. The service
  then checks what is still owed. Sidecar bindings follow sidecar.md 3.4.
- **When the machine service itself has started again** (U15): every start of a machine
  service has an identity, made with it and carried on each WebSocket's opening request.
  The data service compares it with the one it last handled for that machine. The same:
  nothing, so a connection that only drops and returns restarts nothing. Another: **one
  unit records the new identity and records the death of each start of that machine that
  had a sidecar** (its row bound, `lost` or `starting`), but those the opening request
  names as not ended. Only a start of an agent on this machine counts. An item
  without a start number keeps any start of that agent lost until a look proves
  it dead. The death is recorded by the one function that records every death
  (runtime.md 12.4): it writes nothing of a delivery, and a close of that start is
  carried out and not undone.
- **Who is then started again is decided by the rules that start agents, unchanged**
  (permissions.md X1, X10, X12): never an agent with a close of it written, a team that
  is finished or stopped, a project that is archived. An agent the user closed while its
  machine was cut off is closed when the machine is back, not started.
- **A worker's new start is claimed in that same unit**, for each worker among those
  deaths that X10's conditions allow. A manager and a teamlead are started by their
  rules from the row as it then is; a worker found stopped is never started by a rule,
  so nothing later could tell this death from one of its own. No column says why an
  agent died.
- **How the sidecars of before are ended** (U15): by the machine service, at its start,
  after it opens its record and before it listens or connects. It checks the held
  instance lock, the recorded process and its marker as in sidecar.md 2.1. **It is sent KILL and nothing else.** A TERM is a close by hand: the
  sidecar would close its agent and report `closed` (sidecar.md 2.5). A KILL is the
  sidecar's death (sidecar.md 2.6): nothing is reported and the lock is freed. The
  harness is on the sidecar's pipes and goes with it (sidecar.md section 1, item 1:
  within 50 ms, measured). What the harness started in sessions of its own is ended by
  the sweep that every start makes before its spawn, which names the start before it.
- **One that could not be ended** (no signal may be sent, or it is still there after the
  KILL) is named on each opening request by its agent and its start number if known.
  At the change of machine start both tokens of that agent's start end, so the
  sidecar cannot bind again. Its death is not recorded: its row is `lost`, the page shows "its sidecar
  does not answer", and it is the user's sweep, as now; when it is gone the machine
  service's own observation says so, and it goes on as any sidecar that died. Carrying
  them on the opening adds one value to that request and nothing kept anywhere; the
  other way, a look's answer per agent before any death is recorded, would have the
  data service remember that a restart is being handled.
- The turns that were running there are interrupted; that is the cost of this rule, and
  of every upgrade of a machine.

## 6. What the data service sends down

### 6.1 To a living sidecar

[delivery.md](delivery.md), whole: the data service gives every delivery that is not
ended (`give`), the sidecar decides and states its entries (`entry`), the data service
records what is stated. The frames travel as they are, on the WebSocket in both
directions (section 4.1).

### 6.2 To the machine service itself (S4)

The machine service is given work as a sidecar is: after the commit, and again at every
connection.

| The order | Owed from | Its id | What comes back |
|---|---|---|---|
| Start a sidecar for an agent | X25 committed both tokens for the claimed start | The agent and the start number: started at most once | The sweep before the spawn, whether it spawned or why it failed, and the time left. Only the sidecar reports that the harness is up |
| End a sidecar | A launch past its deadline | The start's | No child, signal sent, or why it cannot be done now. A signal is no proof of death |
| End what a dead start left: the sweep for a close of it | A close that is not ended, of a start whose sidecar is known dead ([delivery.md](delivery.md) R8) | The close's id | Per process: ended, alive, not verifiable; the close's outcome is written from it |
| Look at a start | At a connection's opening: an agent not closed whose start has no binding | None | An observation, up the WebSocket (section 5.2). It is not this order's answer: the machine service sends the same by itself when something changes |
| A sweep of leftover processes | The user's order, accepted | The order's | Per process: ended, alive, not verifiable |
| Find the selected harnesses (O5) | The user's request or confirmation (W33) | A request id on this connection | The programs found or a reason for each (M5). No order is kept or given again after a disconnect |
| The behaviour test | The user's request | None | What was found |
| A read of section 6.4 | The request | A request id | The answer, or that it failed |

- **Every method of the runtime that returns a value today becomes an order and a
  report.** The seam is the one `agents` has ([runtime.md](runtime.md) 12.8); `sweep` and
  its `Swept` are the pattern. Measured: 23 call sites of the eight such methods.
- **A start, end or sweep still owed is given again at every connection and acted on once per id**, so the data
  service never needs to know whether an earlier sending arrived.
  At opening the data service first asks for a look at each unbound start.
  A start still owed goes with the same pair of tokens. A repeated order joins
  the execution still running or gets the result kept by the machine service.
- **The machine service reports the result at `/api/v1/outcome`** with the action,
  its id and the start it concerns. The consumer reads the order again and settles
  it once. The HTTP request waits outside the consumer for the commit. Without
  confirmation the machine service reports again with the pause of section 4.1.
  An order already settled gets only confirmation.
- **A close asked while an agent is `starting` waits as a delivery** and is given when
  its sidecar binds (the user's decision 86; permissions.md W29).
- **The launch deadline is the machine's**: made, kept and read there, on its own clock
  (sidecar.md 2.7). The machine answers the start's order with the time left; a duration
  travels, never a time. The data service's timer only brings it to ask.

### 6.3 While a machine is cut off (S5)

Three facts, kept apart:

| The fact | What a lost connection does to it |
|---|---|
| Whether the machine can be reached | The page shows "cut off since" the time it was last heard, on the machine and beside each of its agents. **A machine cut off for 2 minutes (manager: the number) while work waits for it (agents not closed, starts not yet taken) is one line under "needs you"**, with since when; the line leaves when the machine is back (U24), when the last of that work ends, and when the machine is removed. The data service cannot know why a machine is cut off, and says nothing of it. The 2 minutes are one timer ([machines.md](machines.md) 7.1) |
| An agent's own state | An agent whose sidecar had a binding becomes `lost`: the connection is gone, and it is not known dead. Every other agent keeps its state: `starting`, stopped, closed |
| A delivery's state | Nothing. The sidecar goes on with what its file has (decision 174); nothing written meanwhile reaches it, a stop, a close and a take-back included. When the connection is back it is given everything not ended and states each entry ([delivery.md](delivery.md) section 8) |

A start, a sweep or a close that is owed stays owed. No new start is made for a `lost`
agent, so nothing is started twice. A read that needs the machine fails with "the machine is cut
off", or "the machine has not connected yet" for one that never was.

### 6.4 Reads the machine answers (S6)

| The read | Answered by |
|---|---|
| A line's diff | The data service reads locally, from the mirror (machines.md 5). No machine order |
| A row's original frame or a page of originals | The agent's recorded machine. Until an intent can change its machine, one lookup (`output::owner`) serves every start. A row must match the file, start and sequence |
| A machine's processes and leftovers, file sizes and load | That machine. Each size includes the database and its write-ahead log. The data service adds only sizes the caller may read under R13 |
| An agent's output; an approval's whole request | **The data service** (U4): rows of its output file |
| An attachment's bytes | **The data service** (U22) |

The one-machine measurements in [perf.md](perf.md) section 5 distinguish
the source commit, the copy's commit, the ordinary read and the visible
result. Timing the ordinary read uses the same permissions and routes
as the page. The measurement adds no request or grant to the service.

### 6.5 A machine that is removed

Only an `active` machine is served (section 5.1): after the commit a `removed` machine is
given nothing and nothing is taken from it, of any kind. Its opening, a command, a report
and a page of output are answered 410 (section 7). A live read of it is refused before it is
sent, and an answer that comes after the commit is not given to the page. Its connection, if any, is ended right after the commit, and every read still waiting on it
with it. A give read before the commit and sent after it counts as sent just before the
removal. Each write a machine causes reads in its own unit whether the machine is still
`active`, so a report queued before the removal writes nothing after it. A page of output
whose check came before the commit counts as arrived just before it.

What the removal writes, in one unit:

| Of that machine | Is written |
|---|---|
| Each agent not closed, and one whose close is not accounted for | Closed, "its machine was removed": `closed_generation` with no `close_outcome`, since nobody can say what ended there. Its tokens and its pending requests end |
| The deliveries of such an agent | Nothing: they stay as they are, with the agent's state beside them. A role's agent started on another machine is given them there ([delivery.md](delivery.md) section 8, a lost file) |
| The user's sweeps without an answer | Nothing: the page says it cannot be confirmed whether those processes ended |
| A start intended there and not made: an intent delegated there with no team, a team starting, a start asked again and not taken up; the same of a project whose manager runs there | Ended as a failed start, up to the last request recorded. Each waits for the user's `intent start-again` or `project start-again`, so joining a machine starts nothing by itself |

The pause this machine gave proof of is lifted; another machine's proof stands. Nothing on
the machine is stopped or deleted: its processes may go on, and what it had not sent stays
there. Output that arrived before the commit stays readable; what comes after it is refused,
since nothing proves which of it was already on its way.

A machine joined again is a new machine: a new id and an empty directory. What the old
one left on that computer is the user's to end and clear. A manager or an intent that
names a removed machine still names it: **`project start-again` and `intent start-again`
are refused for it, with that reason and with the way out**: a manager is given another
machine by `manager machine`, allowed while it is closed or stopped; an intent is
superseded and its successor delegated, which is the existing `intent supersede`; one whose
team has finished is opened again on another machine (`intent start-again --reopen
--machine`). The refusal also says that work not pushed stays on the removed machine.

**After a manager or a teamlead moves.** An active machine can finish its own history. Check
the start's owner ([data.md](data.md) section 2) for every command, output
position, comparison, page, fragment or stop reason, original frame read,
start, end and targeted sweep. Check the machine registration first. Only the
current machine can prove an agent's start is ahead of the data at opening or
in a start report. Historical reports cannot change a later start. Recheck a
kept command under the author's present rights or return the original result.
Receipts stay on the machine that kept them. A delayed refusal sent elsewhere
names that machine as it was called when the notice was written.

## 7. An agent's commands

**Built in L3.** In both builds the machine listens on loopback for
its agents and sidecars. It keeps and sends the 46 writes in
permissions.md section 2 (machines.md 3.3, M6). It passes on the listed
reads except for R25, which it answers itself. The agent client and
`workriver kept [N]` are built. The other commands follow in
[agents-cli.md](agents-cli.md). The page and M6 share the write
handlers, including the post's file parser, limits and attachment storage.
The page still takes the caller's credential and reads the row back after
commit. M6 carries the command in the request's caller, also when the
handler goes to a blocking thread.

The two-service tests in machines.md 12.1 exercise this path through
a disconnect, an incomplete request and restarts on either side of the
commits. They check a closed sender at replay, the original author after
a machine restart and the two agents' lookups when a mark differs.
During a pause they check that M7 stores new output while M6 keeps its
place and waits for a decision.

**From L3 an agent's command line talks only to its own machine service** ([runtime.md](runtime.md) section 1, S3 above).

**A command that writes is an event: a row of the machine's command table first, whether
the data service can be reached or not.** A row holds its `seq`, a fresh mark, the request's
operation, method, path, content type, size and file names, its body until the outcome
is saved, **the agent that gave it and the number of the start it was given under**,
and its outcome when it has one. The machine service knows both from the token the command came with, since it
was given each start's tokens with the order to start it; the token itself is not kept.

1. On 2026-12-20 the manager kept the opening order of machines.md 3.4
   for commands. The service binds the machine and sends `opened`. On receipt the machine marks the link connected
   and starts the walk. Only then does it send commands, one at a time in
   `seq` order, each with the
   table's identity, its `seq` and the mark made with the row. Each command gets a fresh mark
   (machines.md 3.3). Sending the row again keeps it. Until the link
   is connected a write gets its local number. The measurements keep
   the opening send, binding, receipt of `opened` and connection separate
   ([perf.md section 5.1](perf.md#51-approval-during-replay)).
2. The data service applies each once, in its own unit, which also moves the position
   and writes the outcome beside it: `recorded` with the result, or `refused` with the
   reason. The answer is the outcome. **Asked again for the command at the position, it
   gives that outcome if the mark matches.** One outcome is kept per machine: the next command's unit
   replaces it, and that the machine sends the next command says it holds this one's.
3. The machine service writes the outcome into the row and clears the body
   in the same commit. Only then may it send the next number.

The insert, the choice of who waits, a cut and the local save take turns
under one lock. The caller of a new head on a connected machine waits
for one attempt. A cut before the save gives it the number. A cut after
the save cannot take the answer back. A later caller behind that head
gets its own number at once. Losing the machine itself before it answers
can leave the caller without even a number. The result is unknown.
The caller should check its kept commands before doing anything more.

The machine watches the link and listens for new rows before looking for
work. Only one command is in flight. The machine reads its original body
from the first unanswered row. A new connection starts there too. Without
a waiting caller, including after restart, the machine sends `kept: true`.
An unfinished exchange or a failed local save leaves that same row first.
For a temporary failure the next attempt uses the link's backoff and the
output walk's wait for the earliest retry. An order error (409) stops
commands for the rest of that connection. Output continues. The machine
tries the same head again on a new connection. A 401 (wrong machine,
table or agent) is retried like a temporary failure; the head stays first.
No one waits for an agent to write another row.

The machine has no separate advance notice of a pause. A 503 during
a pause or a 404 from an older service leaves the same command first.
A 409 gives the reason in the machine log and on each agent's own pending
rows. While a gap or a different mark blocks the head, later writes stay
kept on this machine, even after restart. Other machines and the page
can still write. On reconnect the machine asks for the same number and
mark. A reply on the old link cannot answer a new row. See the
[table of answers](machines.md#33-how-the-machine-is-known-and-the-two-checks-c2).

The server checks the machine, table, sender's machine and position before
dispatch and again in the write, under the writer's pause check. Only the
next command runs. Each operation opens one unit. For M6 the same unit
saves the position, mark and the operation's return value as JSON. This
can be null for a change with no return value, an id, a number, a status,
the finding ids of a delivery, or the intent id, display number and card
id of a started to-do. A repeated draft returns its message id, and a
close already accounted for returns `already_closed`, even though neither
writes another delivery. Stop and close answer when the order is recorded,
without waiting for execution. Only a committed result is given to M6.
The page read cannot change it. A repeat needs no live token or second
business write, even after the sender closes.

Any fault that may pass (503) leaves the command without a decision.
This includes a pause, a failed read, a full disk and a file that could
not be stored. The manager classified a transaction lost to SQLite's
own rollback the same way. Nothing committed, so the same command can
still succeed. A decision already committed stands even if readback fails.

If the command itself fails, including a bad body, a missing operation,
a refused write or a handler that panics, another unit checks again. It
records a refusal only for the next number. A copy that committed first
wins. If this unit cannot commit, the sender still needs an answer.

A refusal goes straight back to a waiting caller. If the caller has left
or a cut has given it the number by the time the machine takes the lock
to save that direct refusal, the machine leaves the row unanswered and
sends it again with `kept: true`. A checked success can still be saved
after a cut. Once the machine hands the answer to the caller's request,
losing the HTTP reply leaves the result unknown to the caller.

With `kept: true`, a refusal also posts one system
message addressed to that agent, even if closed. It says which number
was refused and how to read the reason. A blind reviewer's message stays
in the review thread. The notice, its delivery and the fact it was sent
commit together. The same unit can add just this notice on a repeat after
a lost refusal. A success never needs one.

| What happens | The caller is told | Then |
|---|---|---|
| The data service answers | The answer | — |
| The machine cannot reach the data service, earlier work is pending, or this attempt gives no saved decision | The local number and an unconfirmed result. The write may already have committed | Sent in order, marked as kept. Recorded: nothing more; the result is read with `workriver kept N`. **Refused: its agent is told by one notice** (U3) |
| The command itself fails | Its decision once saved | The second unit described above records the reason or finds an earlier decision. If neither can be returned, the machine still needs the answer to this command |
| The machine was removed (L4) | "This machine was removed" | The data service answers 410, on the opening, a command, a report or a page of output. Any of them tells the machine once, and nothing else does: after a cut or a 401 it goes on keeping commands. Told, it keeps no new command, one whose body it was still reading included, forwards no read, and every report still waiting for its confirmation ends. Rows already kept are left as they are and can be read. One without an outcome shows `no answer yet. It may already be recorded.` |
| A forwarded read while cut off | The machine returns 503 when it knows the link is down | Nothing is kept |
| A local lookup (R25) | The list or one receipt, even during a cut | The lookup adds no row |

- **No command takes effect locally.** A worker's command given while cut off reaches its
  teamlead when the connection is back, also when both are on the same machine.
- **What a machine can promise about an agent that is cut off**: a write is kept and its
  caller told so. A read of the data service fails. Nothing new is given to it, and what it was
  given goes on. What the harness
  does with that is its own.
- **A kept command is authorized at the apply, as the agent that gave it** (S8). A token
  says who is asking now; the row says who wrote it and under which start, and the
  machine's word for that is taken (U9). So a later start of that agent, which ends the
  earlier start's tokens, ends them for new requests only: what the agent wrote while
  cut off is applied after an upgrade or a restart of its machine like anything else.
  Whether the agent may do it is judged as it is then: a command of an agent closed since
  is refused as any command of a closed agent is.
- `workriver kept` lists the caller's newest 20 commands across starts on
  this machine, highest number first. The machine indexes `command` by
  agent id and number. `workriver kept N` shows any one of the caller's
  receipts, even an older one, and the whole saved result
  or the absence of an answer. Neither read returns the request body.
  See [R25](permissions.md#6-reads) for a missing receipt and
  [agents-cli.md section 3](agents-cli.md#3-what-a-command-prints) for wording and exits.

## 8. The output

### 8.1 Its path (U4, U5)

1. The sidecar writes a row to the agent's file, as now.
2. The machine service reads one start above its own position in the file
   (sidecar.md section 7). The same snapshot gives its last row, including
   frames. A page holds at most 500 rows or 4 MiB, never
   `raw`. A row larger than a page is sent in pieces by the reader's `part`; a row that
   cannot be read is sent as that; a page with no rows moves the position to the `seq`
   the read looked up to.
3. M7 (machines.md 3.4) asks for the committed position first. A page names
   `after` and `through`. Every whole row lies in `(after, through]`. The limit
   counts body bytes, excluding the envelope. Before a large row, the sender
   finishes the preceding rows and any skipped frames. If the first row is
   98, a normal page can go from 0 to 98. For a split row 98 an empty page
   first advances from 0 to 97. Each piece ends between
   UTF-8 characters and travels alone. A non-final piece names `after` and the
   row at `after + 1`. Only the last travels as a page through that row.
   The data service commits each page or piece before answering. Only a complete
   row advances the position past it. On 2026-12-16 the manager chose to
   resume by bytes. After interruption the sender queries again, reads from
   the number of bytes already stored for the next row and numbers its next
   piece one above the count stored. This works even if the cut changes.
   A piece with a different starting offset gets the current position and
   prefix back without a write, just like a replayed page.
4. Committing a later `seq` publishes `output` and clears only the reason
   for this agent, file and start and any reason without a file for this
   agent and start. A comparison that finds this start stored through
   its head or beyond with no unfinished row clears the same reasons.
   It publishes `output` only if it removed a reason.
   The page reads after the position it has. A hello or head starts sending
   but announces nothing to the page. Neither does a rollback, replay, gap
   or unfinished row. An entire page of skipped frames advances the position.
5. On 2026-12-16 the user chose one line at the end of that agent's output
   when the data service refuses a page or the machine cannot read the file.
   The data service shows the last outstanding reason for that agent and
   publishes the same `output` notice on the first report or a change of reason. R13 reads
   carry the reason even when no new row arrived. A restart forgets it and
   the walk on reconnect reports the problem again if it remains. A temporary
   failure or a machine being offline adds no line.

- **A row of output is named by agent, file, generation and `seq`** (S8).
  A new file has another identity and can start at row 1. A new start in
  the same file may reuse numbers lost after a power failure.
  The data service walks every file by start number, then sequence,
  assembling complete rows within each start. Approvals use the agent,
  generation and request sequence, with a tool from that same file and
  start only. Both reads work from the copy while the machine is offline.
  The page follows new writes across all starts (page.md 21.2). Only an
  explicit frame read uses the local original. The actual file and row
  header must match the requested source.
- The manager chose one background sender. On each connection it listens for
  new output before asking which launches may owe rows, including those
  whose sidecars never come back (data.md 6.3). It compares their heads
  in batches (machines.md 3.4). The hello names the agent, the file gives
  its identity. A hello, a head, a disconnect or a child exit queues that
  start once. A spawn also puts the agent’s earlier unproved starts in the
  old queue. A live sender for one start cannot hold up another start's
  final page or proof. Taking its turn clears its place, so another head during
  the read or the answer can put it back. There is no periodic walk. On
  2026-12-16 the manager chose to retry an unavailable exchange for that
  start alone (machines.md 3.4). An approval may be waiting in the very
  page that failed, with no new row to announce it again. The manager
  accepted the review's rule for the walk. An unavailable old batch
  retries as one batch. Both it and a retried old page stay in the old
  queue and leave other turns free during backoff.
- **One ready command, one page in turn** (proposed by the step's plan,
  accepted with it as a whole, machines.md 3.3). The manager
  kept reports, heartbeats, closes and sidecar frames ahead of both on
  2026-12-20. Before either turn the machine checks its uplink queue.
  Choosing a turn gives the other side the next choice, even on failure.
  A transfer in progress or waiting to retry has no claim on that choice.
  A command can go during a page and pages can go while the command waits
  for its answer. Neither interrupts the other. There is no time bound.
- The manager kept the order within output. Compare the children the machine
  tracks first. Then give each ready start at work one page or piece and
  take one entry from the old queue. Repeat even if those at work keep
  writing. One page, one piece or one Compare batch of up to 500 starts
  counts as one output turn. During a pause of work writes, M6 waits and
  M7 keeps taking pages (manager, 2026-12-21). An approval waits with the
  rest of its file. See [perf.md](perf.md) 5.1 for the measured wait.
- While an agent's machine is cut off, its output is shown up to the last row that
  arrived.

### 8.2 What is kept where (U22)

| | On the agent's machine | At the data service |
|---|---|---|
| The mapped rows | Kept | Kept |
| `raw` | Kept, whole | Not there in this version. Shown only while the machine can be reached |
| `delta` rows | Kept | Kept. Removing them is considered only if their measured share is large |
| Delivery entries and frame rows | Kept | Never sent as output |
| Attachments | — | Their bytes, in a directory beside the two files |

Nothing is deleted anywhere in this version. The always-on machine's disk holds the
output of every agent of every machine.

## 9. The cases

| Case | What happens | What is lost |
|---|---|---|
| A laptop closes that only shows the page, or its ssh forward ends | Nothing. Agents work on; what needs the user gathers. The client says in its own bar that it cannot reach the page service; the page stays and recovers by itself when it can (U25) | Nothing |
| A machine with agents is cut off (a laptop closed, a network gone) | Section 6.3 for the data service, section 5.3 for its sidecars, section 7 for its agents. When it is back: notices from their position, kept commands in order alternating with output (sections 7 and 8.1) | Nothing recorded. Agents on that machine do not reach each other meanwhile |
| A machine restarts while cut off | Its sidecars and harnesses end with it. Its files stay. From L3 these include kept commands, applied when it is back. When its machine service is back it is a machine service that started again (section 5.3) | The turns that were running there; an entry begun and without its evidence ends `unknown` when the agent's next start opens the file |
| A machine service restarts (an upgrade, a crash) | Its sidecars restart with it (U15). Each tries to resume its session unless it is fresh, in which case it starts a new one ([sidecar.md](sidecar.md) 5.1). From L3 commands kept before the restart are applied as before | The turns that were running there; an entry begun and without its evidence ends `unknown` when the agent's next start opens the file |
| **A machine's ssh authentication has expired** (every 20 hours on the working machines, U24) | Its machine service cannot open a new connection: it is a machine cut off, the row above, and after 2 minutes a line under "needs you". The user authenticates on that machine; the machine service's next try connects. Whether a connection already open outlives the expiry is not known | Nothing recorded |
| **A harness's authentication has expired** (U26) | The harness's next request fails; one under way is not cut (as the user told it; not seen live). A turn the adapter sees fail with an error it recognizes as an expired sign-in is "cannot be used now", reason `sign_in` ([delivery.md](delivery.md) section 5): the message that started it is to do again unless the model had answered it, the agent's row carries the fact and since when, and while a message is to do the sidecar tries once a minute. Nothing goes to its teamlead for it. One line per machine and harness under "needs you", with since when, and no control. The user authenticates there and presses nothing. The agent tries the waiting message at the next minute. No idle reminder while the fact is set. Claude took a replacement login without a restart in the Linux fixture. The user's own login remains unverified. An error not recognized as that is an ordinary failed turn | The turn that failed |
| The data service restarts (an upgrade, a crash) | Every machine service is cut off for that long, the one beside it included, and keeps commands from L3. The page shows "not reachable". Sessions stay | Nothing that was committed |
| The always-on machine restarts | The same, and its own agents are a machine that restarted. systemd starts both services (L7, section 10) | The turns that were running on it |
| **The always-on machine's disk is lost** | **Everything workriver recorded is lost, but for what a backup has**, if the user set one up to another disk ([runtime.md](runtime.md) 6.2): the records and the attachments as they were at its time, not the run output. Code committed on the machines is not affected | Everything recorded since the last backup, or everything |

## 10. Running it (U17, U18)

- **The always-on machine** is a Linux EC2 instance. workriver is a package the user
  downloads. Its script writes a systemd unit for each of the two processes, under the ordinary
  user, and turns them on. It is run by the user, and installs nothing into the system.
- **The package** (the user, 2026-12-29). One for all systems, unpacked in `~/workriver`:
  `<version>/install.sh` and `<version>/{linux-x86_64,linux-arm64,macos-arm64}/workriver`. One
  pasted command makes that directory (`mkdir -p -m 700`), unpacks it there and runs
  `install.sh [--data DIR] [--ssh NAME --join JSON]`. Unpacked elsewhere it is refused. The
  always-on machine downloads it; a working machine takes it from there over ssh, so both run
  one version. The script (`packaging/install.sh`):
  - writes the link `~/workriver/bin` to this version's program, the settings (by `init`, below)
    and on Linux `~/.config/systemd/user/workriver-{data,machine}.service`. It uses no sudo and
    changes no settings of a shell. Whatever can refuse comes before the first write. A unit is
    written whole beside the one there and then takes its name. What it writes, and `~/workriver`
    itself, only this account can enter or change.
  - run again, goes on with an install that stopped. From a newer version it upgrades: the link
    moves, the services start again. It asks first when the machine service runs, since that
    machine's agents start again; without a `y` nothing is changed. Where the format of the data
    changes, the question of the next point takes the place of this one.
  - before its first write asks the new program, by `check-data --data DIR`, whether that version
    would change the format of the data ([data.md](data.md) section 5). The answer is the exit
    status: 0 no, or no data yet; 3 yes; anything else, a program that was killed too, that it
    cannot be told or that the data are newer, and nothing is changed. At 3 the one question says
    that the older version cannot open the data after that, and gives the commands to stop
    workriver and to copy the directory. It takes `yes` in full: a `y`, which an agent may send for
    the restart, never stands for the change of the data. The user makes the copy, not the installer
    (the user, 2027-01-01). If one of the two databases is a link, the script stops before the
    question: a copy would hold the link alone. `check-data --stopped` is another question: 0 only
    when nobody holds the lock of either service or of any agent. Neither makes a directory, a lock
    or a database, or changes a record. SQLite may make or rewrite its two side files (`-wal`,
    `-shm`); what it writes there holds no record. The way back, for a workriver on one computer
    only, is in [the recovery skill](../../../skills/workriver-recover/SKILL.md).
  - takes the data directory from `--data`, an absolute path; else from the installed unit; else
    it is `~/workriver-data`. **Stated limit**: macOS has no unit, so who has the data elsewhere
    there gives `--data` at every run. A run without it stops when the link `bin` is there and
    `~/workriver-data` has no `workriver.json`, with `--join` too; it does not look for the
    directory (the user, 2027-01-01). When the directory of the installed services has no
    `workriver.json`, its disk may be away: it stops, and never starts empty data there.
  - stops when units are installed and `systemctl --user` does not answer (an account reached by
    `su`): the user logs in as that account. Stops at `--join` when this machine has a data service
    of its own, and prints the command that ends it.
  - tries ssh as the service will: neither it nor the ssh to a jump host asks anybody, it takes no
    host key not known and borrows no open connection. A unit has not the login's ssh-agent, so
    there ssh is tried without it; a service started from a terminal (macOS, no systemd) has it, and
    there it counts. A login that prints, an empty line too, is refused (git would read it).
  - starts each service through the user's login shell, so that it has the `PATH` and variables a
    login has. What only `.bashrc` sets is not there.
  - gives the machine service's unit `KillSignal=SIGKILL`, which is also how that service ends the
    sidecars of before at its own start (sidecar.md 2.1). At TERM a sidecar closes its agent as by hand (sidecar.md 2.5). Measured on
    2026-12-29: in 33 restarts by TERM the agent came back all the same, since the service was gone
    before it could be told; the line leaves nothing to which of the two ends first.
  - asks for the page's password in the run that wrote the always-on machine's settings; every
    other run prints the command that sets it.
  - on macOS and without systemd prints the commands that start the services, and starts none. After
    an upgrade it adds that what runs keeps its version until it is stopped and started again.
    On day one start the Mac's machine service from a terminal or a login item.
    Decide its normal startup arrangement after cutover (the user, 2026-12-13).
    The always-on Linux machine uses systemd.
  - neither checks nor installs git ([machines.md](machines.md) 4).
- **The two entries** **(designer: the names)**: `workriver serve` is the data and page
  service and `workriver machine` is the machine service.
- **First run.** Before either service starts, the package's script, or the user by hand, runs
  `workriver init --data DIR --name NAME [--page-port N]` once. The parent must
  exist. The same check as for both services (sidecar.md 2.1) makes just the last
  directory at 0700 if missing and refuses a link there or a directory that is
  not private to this account. A lock left by an early start can stay.
  `init` validates the four settings it writes with the reader's rules. It syncs a
  temporary file at 0600 in that directory, publishes it as `workriver.json`
  only if the name is free, then syncs the directory. A second caller can
  briefly make a temporary file but never replaces the first caller's file.
  Neither starts a service.
  The first line names the file where it was written. The `next:` line gives
  the command to start `serve`. Both this command and the socket keep the absolute
  spelling given to `init`, including links above the directory, because `serve`
  compares that spelling. On a mismatch, `serve` gives the recorded socket and
  the command to use. Both commands single-quote the directory for interactive
  shells. Before creating anything, `init` refuses control characters in either
  printed path (the manager, 2026-12-23). The id is a new lower-case
  UUIDv7. The name is NAME. The user chose **47820** as the fixed page port
  (2026-12-23). `init` writes that default unless given a port. Tests always
  supply their own port, which can be 0.
- **On one computer** (the L1 plan confirmed by the user, 2026-12-14). Each takes
  `--data <directory>` and reads `workriver.json` there. A missing directory is
  refused before anything is made or locked. A second start names the service
  already running there (the manager, 2026-12-15). The settings reader follows a link and
  requires a regular file of at most 64 KiB. If the directory or the file is
  missing, either service points to `workriver init`. Neither
  service writes the file or makes up a missing value. A refusal names the file
  and the field. In the development build, `seed` prepares the file if absent.
  The JSON object for the case in [product-path.md](product-path.md) section 2
  looks like this, with the directory and free port chosen for that run:

  ```json
  {
    "machine_id": "01939f5a-0000-7000-8000-00000000c0de",
    "machine_name": "case-host",
    "socket": "/tmp/case/data/api.sock",
    "page_port": 32109
  }
  ```

  A fifth line may be added by hand, `"mirrors"`: the absolute path of the directory the copies
  of the code are in, when not `mirror/` in the data directory ([machines.md](machines.md) 5.8).
  Both services accept it; the data service uses it, and neither looks whether it is there.

  The id is a lower-case UUID and the name a nonempty string. The socket is the
  absolute path of `api.sock` in the data service's directory, also when a test
  runs the machine service in a directory of its own. The port is an integer
  from 0 to 65535 (0 lets the system pick). The file names no harness.
- **Each has its own lock, so both run on one data directory.** `<data>/lock` is the
  machine service's, as built: a second machine service on that directory says so and
  exits. The data service's "only one" is a lock of its own in the place where the
  database is.
- **Directories (after the cutover).** One data directory is the default for everything. Two
  places will be set on their own: where the database is, and where repositories and their
  worktrees are. The user put this off until after the cutover (2026-12-28).
- **The commands the page gives** ([page.md](page.md) 6.2; the user, 2026-12-29). At its start the
  data service looks at its own program's path, links resolved: `DIR/VERSION/<build>/workriver`,
  with `install.sh` in `DIR/VERSION`, `VERSION` its own version and `DIR` of the characters the
  script takes. Then it gives the user's page `DIR` and `VERSION`, and the page builds, to join
  another machine:

  ```sh
  mkdir -p -m 700 ~/workriver && ssh NAME 'tar cz -C DIR VERSION' | tar xz -C ~/workriver && ~/workriver/VERSION/install.sh --ssh NAME --join JSON
  ```

  To upgrade one it is the same with `--data` and that machine's data directory in place of the two
  options: the settings are there. For the machine of the data service it is
  `DIR/VERSION/install.sh --data DATA`, DATA as `serve` was given it, since `serve` compares the
  spelling. A machine whose directory the script would not take gets no command; an older one that
  reports none gets it without `--data`. A program started from anywhere else, as in
  development, gives neither, and the page gives `workriver init` as below.
- **Registering another machine (L4).** The user copies the command that joins it, with
  `machine_id` and `socket` as JSON in it, using the socket path as configured. These are
  two settings, not a credential. Nothing starts on the other machine when the user
  registers it.
- **Joining another computer** (machines.md 3.2, 4; the user, 2026-12-28: 「可以」).
  `workriver init --data DIR --ssh NAME --join JSON` writes the file there: `machine_id` and
  `socket` from the page's JSON, which has these two fields and no other, and `ssh`, the name
  the user gives ssh for the always-on machine.

  ```json
  {
    "machine_id": "01939f5a-0000-7000-8000-00000000c0df",
    "socket": "/home/me/workriver-data/api.sock",
    "ssh": "always-on"
  }
  ```

  The key `ssh` makes it a joined machine's file. Any other field is refused by its name, and
  `serve` refuses the file and names the command to run. The file can also be written by hand.
  `init` asks nothing, so that an installer can run it: exit 0 when the file is written, and
  when it already says the same (`already joined`); exit 1, with nothing changed, when it says
  something else or a value is refused; exit 2 for wrong arguments. `next:` gives the command
  that starts `machine`, which prints `connected to NAME` at its first connection.
- **The always-on machine's own row.** The data service reads its machine's id from the
  configuration file, the same value the machine service beside it reads, and at its
  first start makes that row. So "the always-on machine", the default of a manager's
  machine (U23), is that id. Its row cannot be removed. Only an empty machine
  table admits this first registration. A later start requires that same local
  row with the same name. Another machine's id, even after removal, is refused.
  Neither a machine added on the page nor a connection can supply or change
  the local identity.
- **A project's manager** runs on the machine its own row names, the always-on machine
  by default (U23; decision 185). That decides where the manager's process and its working copy are,
  and nothing about a repository.

## 11. What goes, what is new, and the order of work

Counts are measured at `eb1510f`, by `wc -l` and by counting matching lines; a count of
lines that name a thing is not a count of lines that will be deleted.

### 11.1 What goes

| Where | Goes |
|---|---|
| sync.md | The whole file (208 lines), but its premise that code travels by git |
| [data.md](data.md) | Sections 1, 2 and 5, and section 4's items 2 to 5 (244 of 659 lines); `owner` in every table and key; `hub`; the local tables of sync; `delivery_seen`; the four derived chat tables; the tables of the merge queue and `message.resend_of` (U10) |
| [permissions.md](permissions.md) | 15 rows of sync and the page machine (L2 to L4; P1 to P6, P8; W35; X4, X15, X20, X21); W19 to W21 and W31 (U10) |
| [README.md](README.md) | 11 of its 40 one-way doors (1 to 4, 10 to 13, 17, 26, 34); "page machine" on 218 lines of 13 files |
| `workriver-store` (2,837 lines) | The crate as a package of its own: what stays of it folds into the binary's module tree `store/` (U6). Of it, `apply.rs`, `whole.rs`, `stream.rs` whole (477); `places.rs` whole (347) and the capture of a write (U21); `owner` on 56 lines, `packet` on 68, `stream` on 223. Of its tests: `increments.rs`, `whole.rs`, `derived.rs` whole (555). **Done in step 4 (g)**: what was left (833 lines, its tests 957) is `store/`, and the crate is gone |
| `workriver-chat` (3,525 lines) | The derived tables (83 lines), the orderer and the recipient's side (99), the page machine (40), the epoch (38). Of its tests: `streams.rs` and `derived.rs` whole (208), most of `catching_up.rs` and `positions.rs` (608). The page-by-page read of a long backlog in `volume.rs` stays, on `pos` |
| The binary's modules | `owner` on 233 lines, `Side` on 164, the page machine on 148; `Side::` on 69 lines of seven modules. The merge queue on 53 lines and resending on 55 (U10). The user's token, the instance and its challenge (U7). `sync` and `link` were never built |
| SQL (U6) | Six modules of the binary each hold a `sqlite.rs`, the chat crate holds its own, and the machine's record and the seed write SQL directly: all of it moves into the store package, `store/`. **Done in step 4 (g)**, by then eight modules (access, agents, delivery, files, inputs, merges, projects, work), `node`'s schema and the seed's clock besides. The types hold it: the store's connection is its own but under the tests' feature `stand-in`, so no statement outside the store compiles without it, and CI checks the library so; a test of the tree (`tests/boundaries.rs`, `no_sql_outside_the_store`) holds the library's name, which the types do not |
| The client | Everything that finds, checks and runs the workriver executable, and its own sign-in (`login.rs`, 525 lines; the command part of `core.rs`) (U20) |
| The sidecar's design | What U15 and U16 remove (section 2) |

### 11.2 What is new

| New | Rests on |
|---|---|
| The API under `/api/v1/` and its WebSocket; the ssh forward; heartbeat and reconnect | The socket file, M0 and M1 are exercised together in `link`. They run separately in L1. The forward comes in L7. One hop of a kept-open ssh connection was measured at p95 13.7 ms (recorded in the former sync.md) |
| The machine service as a process of its own | `agents/sidecars/` is the machine's half already: 3,002 lines and 1,011 of tests |
| The runtime's seam as orders and reports | 23 call sites; `sweep` and `Swept` |
| The command table, "kept", the one outcome beside the position, the notice of a refusal, `workriver kept` (L3) | The position rule of sidecar.md 3.5 |
| The output's table, its sending, the files of an agent in order | The reader of `workriver-sidecar` |
| Sign-in by password and stored sessions | RustCrypto argon2 for the password, workriver for the sessions (4.2) |
| The store package holding all SQL: `store/`, a module tree of the binary | `workriver-store`, folded in; the modules' `sqlite.rs` files |

### 11.3 The order of work

Every step leaves the whole suite green. Steps 1 to 7 need one computer.

| Step | Does |
|---|---|
| 1 | Facts out of `owner`: the machine columns are added and read |
| 2 | One writer in chat: `pos` at the post |
| 3 | One keeper, as far as two sides allow (done): delivery's states and rows as the delivery.md of then had them, held by a test of every combination (step 4's part (h) writes them again); leftover processes named by workriver's marker alone; a start's end written in one entry. **A thing and its delivery in one unit is not in it: the store refuses a unit that writes two sides, so it is step 4's** |
| 4 | One store, one side. Each part is a merge that leaves the suite green; their order is below the table. **(a)** the inventory's rows no code performs go, and the reactions' calls of `authorize` as workriver; **(b)** notices say the kind only (U21): places go from the store, the entry and the page; **(c)** the page machine goes: `hub`, serving, the three ways to serve, the chat routes' `hub`; **(d)** the store without streams or capture, `Side` and `owner` gone with every caller, and with them what is defined by two sides (the arrival of a message between sides and `message.ord`; the consumer's pass, position and units per side; the seed's second store; the tests that copy a stream), in one merge; **(e)** (done) what one unit now allows: a channel's one message at a `pos` held by a unique key (`message_pos`, chat.md 3.1), "not here yet" gone from the reads and the refusals (a row a request names and that is not there is refused; a message, an agent or a task a row of ours names and that is not there is a fault; an intent id that names no intent has no team, chat.md 4, so its channel is refused like one not yet delegated, wherever the id came from); **(f)** (done within (h)) the walk that repaired the difference between two sides at a death goes; **(g)** (done) all SQL into the store package, `store/`, and `workriver-store` folded into it (U6); **(h)** delivery as [delivery.md](delivery.md) has it (below) |
| 5 | The machine service as its own process, reached through `/api/v1`: orders and reports, the heartbeat. Of delivery it carries two frames, `give` and `entry` |
| 6 | The output at the data service |
| 7 | An agent's commands through the machine service (L3) |
| 8 | Through ssh: a machine joined by the user; the cases of section 9 for real |
| 9 | The systemd units (L7), the configuration file and its directories |
| Apart, in any order before 4 | The merge queue and resending deleted (U10); lists returned whole, after step 2 (U8) |
| Apart, before 8 | Sign-in by password; the client as a window |

**Step 4's parts (designer). The order: (a), (b) and (c) in any order; then (d); then
(h); then what is left of (e); then (f); then (g); then step 5.** (a), (b) and (c) are
taken off (d); (d) cannot be divided: a write names its side, every synced row
holds its `owner`, and the store checks each against the other, so the argument, the column
and the check go together, and the code written for two sides cannot be compiled without
them. Nothing temporary is kept between the parts: (d) writes a message's delivery row in
the unit of its post, so no arrival for one side is ever written. **From (d) to step 5
there is one process, which is the data service and the machine service of its own
machine together**: an intent delegated to another machine is recorded, and nothing of it
runs before step 5, as nothing of it runs today (the exchange was never built). Between
(c) and (d) stream P already has one writer, by one process per data directory (the
directory's lock) and by no product code copying a stream into another store (`apply` and
`packets_after` are used by the seed and the tests only, and the seed names the one store
that writes P); (d) removes the question. An agent's row keeps taking its machine from
that process until step 5, where the row is
written by the data service and takes the intent's machine ([data.md](data.md) section 2):
the checks "on this machine" turn into orders to a machine there, not here.

**Part (h), delivery (designer).** It comes after (d). (d) makes the consumer one-sided
and writes a message's delivery row in the unit of its post; **the delivery code of step 3
and its test of every combination it moves as they are and rewrites none of their rules**:
a test changes only where its setup wrote a post and its delivery in two units; (h)
deletes them. It comes before (e), (f) and (g): what is
left of (e) is the channel's one message at a `pos` (its take-back is (h)'s, and a role is no
longer claimed); (f) only deletes the walk, which (h) itself deleted with the consumer's
reads it walked, so (f) has no code; and (g) moves the
SQL that is then left, so none is moved that (h) writes again. It comes before step 5,
which puts these frames under `/api/v1/`, after which their shape is hard to change.

| | |
|---|---|
| At the data service | The delivery module: write a row, give (after the commit and at every `hello`), apply a statement, tell the sender. A death writes nothing of a delivery. A role's agent row is made with its project or its intent. The agent row's fact "its harness cannot be used", with the reason and since when |
| At the sidecar | The entries of the agent's file, read by every start; the one loop that decides when and which first; the one rule for a harness that cannot be used now, with the look at the file once a minute ([delivery.md](delivery.md) section 5) |
| The frames | `give` down; `entry`, `unusable` and `usable` up |
| Merged code it replaces | Step 3's delivery module with its table by combination and that table's tests; the consumer's handling of `take`, `outcome`, `used` and of a dead start's deliveries; in the sidecar's core, the action record and the outcomes. Most of the table and its tests go, the rest is written again and is smaller. Not measured line by line |
| Before it is built | The measurements of [delivery.md](delivery.md) section 10 |

**The Codex adapter (branch `feat/n2-4-adapter`) and part (h).** What the adapter does
for a prompt, an interrupt, an answer and a close stays. Its seam changes in one place,
"cannot be used now" ([sidecar.md](sidecar.md) 8.2, section 10): its schedule of quota
reads (`adapter/codex/quota.rs`: the `waiting` argument, the 30-minute timer, the reset
time) and `Adapter::waits` go; it names the reason of a turn that failed so, and makes
the rate-limit read for the reason `quota` when the core asks. The branch made that
change and was merged with part (h)'s core; before the merge it was built and tested
against the core of its time, and the cases that need (h)'s core run since the merge
([sidecar.md](sidecar.md) 14.1.3, "whose part is whose").

**Not in any step yet (designer).** [permissions.md](permissions.md) and
[data.md](data.md) no longer have a project's approval mode (W2's part, W4,
`project_machine`), a machine's route (L1, `route`), L5, L6, P0, P7 and P9 to P12; section
11.1 names none of them. The approval mode is gone from the code and the page as well:
every agent starts under `auto`, a constant of the launch, not read from anything
([sidecar.md](sidecar.md) 5.1). The code has the route as a command of the user; whose it
is is open (the manager's or the user's).

Segment N5 (the connection and the exchange) is replaced by steps 5 to 8. Of N6, offline
is section 9; supersede and split stay as they are; changing the page machine and the
upgrade between machines go.

### 11.4 The cutover to main (the user, 2026-12-12)

| The user | What it decides |
|---|---|
| «一起做完» | **Several machines are built before the cutover.** `next` replaces `main` once, with several machines working. The decision is of N5, which is steps 5 to 8 ([README.md](README.md) section 9.2). That step 9 (the systemd units, the configuration file and its directories) is also done before the day is the cutover plan's own prerequisite, not the user's word: the always-on machine is started by those units and a machine is joined by that file. Nothing is built for a time with one machine only (no refusal of a delegation to another machine) |
| «a» | **Sign-in by password is built before the cutover** (section 4.2) |
| «a» | **On the day the old system is wound down first.** Its agents, on every machine, deliver or stop, and what is open is written down; the old service is stopped; the new one is started; projects and open work are entered again by hand. The two systems never run side by side |
| The user, 2026-12-13 | Join all three machines on cutover day. Use workriver for one project that day and enter the other projects the next day. Those projects spend one day without workriver |
| «b，旧文件手动放到其他backup的地方» | **The new system uses the same data directory as the old.** On the day the user first moves the old system's files to a backup place by hand. The manager's reading of it: the data service then starts on an empty directory, nothing is built to read or to step around old files ([data.md](data.md) 6.4), a directory that holds files not the store's own still refuses the start where the store checks ([data.md](data.md) 6.1, `attachments`), and the day's written steps name what to move |

## 12. What is still open

**One-way doors**, to be right before they are built: one writer, with no `owner` and no
key that holds it (S1); the machine service decides nothing (S2); the shape of
`/api/v1/` once main is cut over (U13); a command is a row with a number before it is
sent (S3); a row of output is named by agent, file, generation and `seq` (S8); every joined machine
is an administrator of the data (U9); no command line is the user (U7).

**Open, and whose it is:**

| | Whose | What |
|---|---|---|
| A password reset as a feature; the sidecar's connection as an API; placing work by what tools a machine has | The user's, deferred until after the cutover to main | — |
| Heartbeat and reconnect numbers; one read per 0.2 s | The manager's first values | Tuned by measurement |
| How the two processes are started on a machine used alone that is not Linux | The manager's | U17 settles the always-on machine only |
| The names of the two entries; a machine's id given at the join; how a piece and an unreadable row of output are stored | The designer's | Proposed here, not confirmed |

**Numbers nobody has**, each with how to get it. None is relied on above.

| The number | How |
|---|---|
| Bytes sent up per agent-hour, and the share of `delta` rows | A real session doing ordinary work: per hour, the sum of the lengths of `body` by kind, `raw` left out |
| How far output falls behind commands and orders under a backlog | A day's output held back on a machine, then connected while a close and a command are given |
| The page's reads against [perf.md](perf.md)'s tiers with the application on another computer | The page's scripts through an ssh forward: a real remote, and one computer with a fixed added delay; per item with the count of requests |
| A message's and a close's path across the API | perf.md's method, at step 8 |
