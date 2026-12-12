# next: the agents' command line, the brief and the guides

**Status: a design for review; nothing of it is built.** The main document is
[README.md](README.md). This file is the cutover's unit for what an agent is told and what
it can type. It follows [permissions.md](permissions.md) row by row and adds no row.

What it settles: every command an agent has (section 2), what a command prints and what it
says when refused (3), how it reaches the service (4), what an agent is told at its start
and with each message (5), the brief (6), the guides in the binary (7), what is built and
in which order (8), the tests (9), and what is open (10).

## 1. The rules of this design

1. **Three sources tell an agent what to do, and each fact is in one of them.**
   The *start guide* (in the session's system prompt): who it is and the few rules that
   must survive a compaction. The *brief* (a command): the state of its work, read from the
   database now. A *recipe* (a command): how to do one kind of thing, read when needed.
2. **Every word of the start guide is paid at every start.** It holds no command's
   options, no recipe and no state. Its budget is 230 words for a role.
3. **The command line knows no role.** It has one tree; the service refuses what the
   caller's row does not allow (permissions.md rule 2). "Per role" below says which rows
   allow, not what the program checks.
4. **A command is one row and one request.** It reads nothing first, keeps nothing on
   disk and retries nothing.
5. **Standing facts are in the brief; commands are for acting and for what changes.** A
   read that only the brief needs gets no command.
6. **Nothing is built for N5.** `workriver kept` (R25) has no command until a machine
   keeps commands.

## 2. The commands

`ID` is always a full id ([README.md](README.md) section 10, item 11). A place is
`--project ID` or `--intent ID`, with `--thread MESSAGE` for a thread. A recipient is the
wire's own word: `human`, `manager`, `teamlead` or `agent:ID`, at most one.

**One rule for text.** A command with one text takes `--text T` or `--file PATH` (`-` is
standard input); a command with two (`intent edit`, `intent delegate`) takes
`--goal-file`, `--brief-file`. The guides show `--file` with a here-document for anything
longer than a line, so no shell quoting stands between a model and its text. This replaces
`--note` and `--handoff-file` of [runtime.md](runtime.md) section 11 (names there are
two-way). In the tables `PLACE` stands for the place's options and `TEXT` for `--text`
or `--file`.

### 2.1 Every agent

| Command | Route | Row |
|---|---|---|
| `brief` | `GET /api/brief` (**new**) | R18 |
| `guide [NAME]` | none: printed from the binary (section 7) | R23 |
| `chat post PLACE [--to R] TEXT [--attach PATH]…` | `POST /api/chat/post` | W23, T18, T19; files W32, T20 |
| `chat read PLACE [--before POS] [--limit N]` | `GET /api/chat` | R14 |
| `chat show MESSAGE [--save DIR]` | `GET /api/messages/{id}`; with `--save`, `GET /api/attachments/{id}` for each of its files | R14; R16 |
| `task show TASK` | `GET /api/tasks/{id}` | R7; R8 |
| `task list INTENT` | `GET /api/intents/{id}/tasks` | R7; R8 |
| `task start TASK` | `POST /api/tasks/{id}/start` | T8 |
| `task deliver TASK TEXT [--finding 'P1 …']… [--reviewed SHA]` | `POST /api/tasks/{id}/deliver` | T9 |
| `task evidence TASK --command C --result R` | `POST /api/tasks/{id}/evidence` | T10 |
| `task note TASK TEXT` | `POST /api/tasks/{id}/notes` | T10 |

A manager is refused the five `task` writes by their rows. A blind worker has this table
and nothing else: every other command is refused by its row, before its delivery and
after. `--finding` is given once per finding; its first word is the level (`P1`, `P2`,
`P3`) and the rest is the text.

### 2.2 Manager, teamlead, worker (not a blind worker)

| Command | Route | Row |
|---|---|---|
| `intent show INTENT` | `GET /api/intents/{id}`: the intent, its team, its lines, its merge requests with results | R4, R5, R6, R9 |
| `agent show AGENT` | `GET /api/agents/{id}` | R12 |
| `agent list --project P [--intent I] [--closed]` | `GET /api/agents` | R12 |

### 2.3 The manager

| Command | Route | Row |
|---|---|---|
| `todo list PROJECT [--archived]`, `todo show TODO` | `GET /api/projects/{id}/todos`, `GET /api/todos/{id}` | R21 |
| `todo add PROJECT --title T [TEXT] [--size S\|M\|L]`, `todo edit TODO …` | `POST /api/projects/{id}/todos`, `…/todos/{id}/edit` | W18 |
| `todo rank TODO N`, `todo archive TODO`, `todo restore TODO` | `POST /api/todos/{id}/rank`, `/archive`, `/restore` | W18 |
| `todo start TODO` | `POST /api/todos/{id}/start` | W18a |
| `intent add PROJECT --title T TEXT [--size …]` (the text is the goal) | `POST /api/projects/{id}/intents` | W8 |
| `intent edit INTENT [--title T] [--goal-file F] [--brief-file F] [--size …]` | `POST /api/intents/{id}/edit` | W9 |
| `intent lead INTENT --harness H [--model M]` | `POST /api/intents/{id}/lead` | W10 |
| `intent rank INTENT N` | `POST /api/intents/{id}/rank` | W11 |
| `intent delegate INTENT --machine M [--brief-file F]` | `POST /api/intents/{id}/delegate` | W12 |
| `intent start-again INTENT` | `POST /api/intents/{id}/start-again` | W13 |
| `intent abandon INTENT` | `POST /api/intents/{id}/abandon` | W14 |
| `intent supersede INTENT --title T TEXT` | `POST /api/intents/{id}/supersede` | W15 |
| `intent split INTENT --title T TEXT` | `POST /api/intents/{id}/split` | W16 |
| `intent done INTENT` | `POST /api/intents/{id}/done` | W17 |

`intent lead` is a command of its own, not options of `intent edit`: the two are two
routes and two rows, and a command is one request (rule 4).

### 2.4 The teamlead

| Command | Route | Row |
|---|---|---|
| `team finish INTENT TEXT` (the handoff) | `POST /api/intents/{id}/finish` | T1 |
| `line add INTENT --title T [--repository R --branch B --base BASE] [--worktree W]`, `line edit LINE …` | `POST /api/intents/{id}/lines`, `/api/lines/{id}/edit` | T2 |
| `line close LINE TEXT` (the handoff), `line drop LINE` | `POST /api/lines/{id}/close`, `/drop` | T3 |
| `line reopen LINE` | `POST /api/lines/{id}/reopen` | T4 |
| `task add INTENT --kind implement\|review\|research\|gate --title T TEXT [--line L] [--after TASK]… [--reviews TASK] [--blind] [--cause FINDING]`, `task edit TASK [--title T] [TEXT]` | `POST /api/intents/{id}/tasks`, `/api/tasks/{id}/edit` | T5 |
| `task assign TASK AGENT` | `POST /api/tasks/{id}/assign` | T6 |
| `task assign TASK --new NAME --harness H [--model M] [--dir D]` | `POST /api/tasks/{id}/assign-new` | T6a |
| `task drop TASK` | `POST /api/tasks/{id}/drop` | T7 |
| `finding decide FINDING accept\|reject\|defer [TEXT]` | `POST /api/findings/{id}/decide` | T11 |
| `merge request LINE --branch B --sha S` | `POST /api/lines/{id}/merge-requests` | T12 |
| `merge withdraw REQUEST` | `POST /api/merge-requests/{id}/withdraw` | T13 |
| `merge done REQUEST --sha S --how fast_forward\|merge_commit\|other`, `merge failed REQUEST TEXT` | `POST /api/merge-requests/{id}/done`, `/failed` | T13a |
| `agent start INTENT NAME --harness H [--model M] [--dir D]` | `POST /api/intents/{id}/agents` | T14 |
| `agent stop AGENT --generation G --turn N` | `POST /api/agents/{id}/stop` | T15 |
| `agent close AGENT --generation G` | `POST /api/agents/{id}/close` | T16 |
| `agent resume AGENT` | `POST /api/agents/{id}/resume` | T17 |
| `agent read AGENT [--limit N]` | `GET /api/agents/{id}/output` | R13 |

`agent show` prints the start number and the turn that `stop` and `close` must name
([README.md](README.md) 9.1 item 25: exact targets).

### 2.5 Rows an agent has that get no command

| Row | Why none |
|---|---|
| R2, R2a, R3 (a project, its repositories, machines and harnesses) | Standing facts: the brief prints them for the role that needs them (rule 5). The routes stay for the page |
| R10 (an approval's summary) | Only the user answers an approval. The brief lists the pending ones; the notice in the channel says the rest |
| R17 (a code diff) | An agent reads code with git in its worktree |
| R19 (leftover processes), R20 (load) | A teamlead cannot sweep (W30 is the user's) and no decision of a manager reads the load on one machine |
| R25 (`kept`) | Rule 6 |

**To be corrected in the other files** (unit D1): R23 is not a route (section 7), so its
row says "printed by the binary; no request"; `workriver note` and `workriver kept` leave
runtime.md section 11's list, which takes this section's spellings.

## 3. What a command prints

Text for a model: no JSON, no colour, no table borders, no banner, no hint.

1. **A write prints one line**: the record's kind, id and state after the write, and the
   ids it made. `task 0193…c1 doing`; `task 0193…c1 delivered; findings 0193…d2 0193…d3`;
   `message 0193…aa to teamlead`.
2. **A read of one record** prints `key: value` lines, its text fields last. **A list**
   prints one line a row: id, state, then the title.
3. **Every output is bounded, and every cut says how to get the rest.** A list prints at
   most 50 rows; `chat read` and `agent read` print 20 (`--limit` up to 200). A text field
   prints its beginning, as chat already cuts a long message (12 lines). A cut is one last
   line: `… 31 more: workriver chat read --intent ID --before POS`, or `[cut: workriver
   chat show ID]`. So no command prints more than about 250 lines unless asked.
4. An id is printed in full, once per record. A time is UTC, to the minute.
5. `chat read` prints, per message, one head line (`pos`, id, author, recipient, replies)
   and the text under it, oldest first, so the newest is the last thing read.
6. `agent read` prints, per output row, its kind and its first line; a tool's row its
   command and its exit. Which kinds it leaves out is settled when it is built (10.1).

**A refusal** is one line on standard error and exit status 1:
`refused (invalid, work.approval_pending): T1: an approval of the intent's agents is
pending`. The kind,
the code and the sentence are the service's own (`http/answer.rs`); the command line adds
nothing and has no text of its own for any refusal of the service.

| Exit | Means |
|---|---|
| 0 | Done; the line printed is the record |
| 1 | Refused by the service; nothing was written |
| 2 | The command could not be read (the argument parser's message) |
| 3 | The service was not reached, or answered 503. Nothing is known of the write. The message ends: `If your shell is sandboxed, run workriver commands outside the sandbox.` |

An ended token (a later start of this agent has its own) is exit 1 with the service's
reason; the guide says to stop then ([runtime.md](runtime.md) 4.1).

## 4. How a command reaches the service and who it is

As built today, and unchanged (`workriver-sidecar/src/host/harness.rs`, `environment`):

| In the agent's environment | Used by the command line for |
|---|---|
| `WORKRIVER_PORT` | The address: `http://127.0.0.1:<port>`. No discovery, no file read |
| `WORKRIVER_TOKEN` | `Authorization: Bearer <token>`. The one proof of who calls; never printed, never in an error |
| `PATH`, this binary's folder first | So `workriver` is the service's own build |
| `WORKRIVER_HOME`, `WORKRIVER_AGENT` | Not read by an agent's command |

- A command with no `WORKRIVER_TOKEN` or no `WORKRIVER_PORT` prints `workriver: this
  command is for an agent workriver started; the user acts on the page` and exits 2. It
  never falls back to anything of the user's.
- The client is `ureq`, already a dependency, with its proxy reading turned off (it would
  otherwise take `HTTP_PROXY` from the agent's shell); its `multipart` feature carries
  `--attach`. Turned down: a client of our own over hyper, which is more code for one blocking call.
- For Codex the five values are set through the thread's shell environment policy
  ([sidecar.md](sidecar.md) 5.1). **A shell start-up file that replaces `PATH` or one of
  the names wins over it**: such an agent's first command fails with exit 2 or "command
  not found". Until the behaviour test (W34) exists nothing detects that before the
  agent does; it is a stated limit of the first day.
- With N5 the address becomes the machine service's. Nothing an agent types changes.

## 5. What an agent is told

### 5.1 At its start: the start guide

One text per role: `manager`, `teamlead`, `worker`. The data service writes it into
`launch.json`'s `guide` with its hash (today `guide: None`,
`agents/sidecars/files.rs`); the adapters already give it to a new session and before the
next prompt of a session that holds another ([sidecar.md](sidecar.md) 5.1). A blind
worker's launch says `worker`, so it gets the worker's text; its brief says it is blind.
No new field, no table of harnesses.

**The part every role gets:**

```
workriver started you. It records a project's work and carries messages between the
user and the agents.
- Run `workriver brief` now, and again whenever you do not remember your work. It prints
  who you are, your ids and the state of your work.
- People and agents see only what you send with `workriver chat post`. Nothing else you
  write reaches anyone. A message you are given begins with a line that names its sender,
  its place and its id; answer in that place.
- workriver commands talk to a local service and need to run outside the sandbox.
- A refusal says why. Do not repeat it unchanged and do not work around it. If it says
  your token ended, stop.
- You are prompted when something is for you. Do not poll and do not wait in a loop.
- `workriver guide` lists short recipes. Read the one you need before the first time.
- Write to the user in the language the user writes in.
```

**The manager's part:**

```
You are the manager of one project. You face the user and coordinate the project's
intents: its to-dos, which intents run and where, and the order in which teams merge.
You never read or change code and you never merge.
Follow the user's word. A team does not know the project's rules unless you write them
into the intent's brief when you delegate it. Recipe: `workriver guide manager-work`.
```

**The teamlead's part:**

```
You are the teamlead of one intent. You split it into lines (a branch each) and tasks,
start workers and give them tasks, decide findings, and merge your lines when the
manager or the user says so in the channel.
Follow the user's word, and the manager's on priority and the order of merges.
Recipes: `workriver guide plan`, `review`, `merge`.
```

**The worker's part:**

```
You are a worker of one intent. Your teamlead gives you tasks; follow its word and the
user's. For a task: `workriver task show ID`, `workriver task start ID`, do it, then
`workriver task deliver ID --file -` with a note of what you did and how you checked it.
Ask your teamlead in the task's thread. If your brief says you are a blind reviewer, you
see that one task and its thread and nothing else. Recipe: `workriver guide task`.
```

**The one sentence for Codex's sandbox** is the fourth line of the common part:
`workriver commands talk to a local service and need to run outside the sandbox.` It
lives in the common part, in `crates/workriver/guides/start.md`, and so reaches every
agent of every harness. Why there and not in the Codex adapter: it is true of any
sandboxed shell (Claude Code's too, when the user turned one on); one text has one hash,
so a changed sentence reaches resumed sessions by the rule that exists; and no table
picks a text by harness. It was measured as a line of a prompt
([accept.md](accept.md) 3.1: without it 0 of 3, with it 2 of 2), not yet as a line of the
system prompt: the first slice's acceptance measures that (9.3). Exit 3's message says it
a second time, at the moment it matters, for no start-up cost.

**What this costs on Codex**, stated, not solved: each workriver command is run outside
the sandbox, so Codex's automatic review looks at each one (a model call of the review).
A review that denies one puts a `denied` card on the user's page for a minute. How often
is measured in the rehearsal (10.1).

### 5.2 With each message: the head

Every message reaches an agent as one head line and then its text, unchanged
([chat.md](chat.md) 3.2). The head is built by `Chat::form`; today it reads `From agent ID
(worker), in the channel of intent ID, in the thread of message ID; message ID.` and does
not name the record of a notice. It becomes:

```
[workriver] from <who> · place: --intent ID --thread ID · message ID · about task ID
```

- `<who>` is `the user`, `workriver` or `agent ID (role)`, the role from the records.
- **The place is spelled as `chat post` takes it**, so a reply copies it. Nothing is
  taken from the turn; a post still names its place.
- `about <kind> ID` is there for a notice only (`record_kind`, `record_id`), so "Assigned
  to you." names its task and a delivery names the task delivered.
- A reply to an agent names it: `--to agent:ID`, the id in the head.

Nothing else is added to a message. A notice's sentence stays the fixed sentence its
owner writes (`work/posts.rs`); what to do on a notice is in the start guide (a worker's
task) and the recipes, not repeated in each message.

### 5.3 After a restart, a compaction, an upgrade

A restarted agent is told by the restart message that exists (decision 90); the start
guide's first line makes it run `brief`. A session that lost its memory in a compaction
still holds the start guide. An upgraded binary's guide has another hash and goes before
the next prompt (sidecar.md 5.1). Nothing new is built for any of the three.

## 6. The brief

`workriver brief` is one read snapshot of the data service, answered as JSON by
`GET /api/brief` and printed by the command line under the rules of section 3. Its content
is [runtime.md](runtime.md) section 7's table, with these changes:

- **"Messages that @ it and it has not answered" is dropped**: whether a message was
  answered is not tracked ([README.md](README.md) section 10, item 16). The brief has what
  waits for the caller (its deliveries not ended, first line each) and the last 10
  messages of its channel.
- A teamlead's brief also names the harnesses installed on its machine (so `agent start`
  needs no read of R3).
- Every list is capped at 30 rows with section 3's cut line; a brief stays under 200
  lines.

The skeleton, for a teamlead (the other roles drop sections):

```
You are lead-a, agent ID, the teamlead of intent ID "Title" in project ID "Title". Start 3.
Goal: …                                   Brief (the project's rules): …
Supersedes intent ID; its handoff: …      (or: Split from …)
Repositories: web  base /…/repos/ID/web  worktrees /…/repos/ID/web.worktrees  (remote)
              tools  not usable here (a local path on another machine)
Local files: /…/repos/ID/.local/          Harnesses here: claude, codex
Team: working
Lines:   ID open   feat/sign-in  "Title"
Tasks:   ID doing  implement  agent ID  "Title"        (delivered ones: note's first line)
Findings to decide: ID P2 on task ID: first line
Waiting on the user: gate ID "Title"; approval ID of agent ID
Merge requests: ID line ID sha … requested   (merge when the manager or the user says so)
Agents:  ID w-1 worker idle start 2 turn 14
Waiting for you: message ID from agent ID: first line
Channel (last 10): …
Your notes (last 5): …
```

| Role | Sections |
|---|---|
| Manager | Who; the project's repositories (source, machine); each intent: id, state as the page shows it, machine, cut off or not; merge requests across intents with results; open to-dos; what needs the user; machines with harnesses and quota; waiting for you; the project channel's last 10 |
| Teamlead | The skeleton above |
| Worker | Who; its tasks `todo` and `doing`, each with its text; the delivery notes of the tasks each comes after; the thread's last 10; waiting for you |
| Blind worker | Who, with `You are a blind reviewer: you see this task and its thread only.`; its task's text; its thread; nothing else, before its delivery and after (R18) |

## 7. The guides in the binary

Markdown files in `crates/workriver/guides/`, embedded with `include_str!`.
`workriver guide` prints the list, one line a guide; `workriver guide NAME` prints one.
Both print from the binary and make no request: the text is in a program any process may
read, so a token proves nothing there, and a guide can be read inside a sandbox.

| Name | For | Holds | Words at most |
|---|---|---|---|
| `manager`, `teamlead`, `worker` | That role | Its start guide, as section 5.1 (to read again) | 230 |
| `chat` | All | Places and threads; the one recipient and who each word reaches; a here-document; files | 250 |
| `task` | Worker, teamlead | Start, evidence, a note, deliver; a review's findings and the commit reviewed; a blind review | 300 |
| `manager-work` | Manager | A to-do to an intent; the brief of an intent; delegate; answering a merge request (wait, or merge now); supersede and split; done | 400 |
| `plan` | Teamlead | Lines and the four branch prefixes; where the base and the worktrees are; tasks, `--after`, gates; starting, assigning, stopping, closing and resuming workers; an idle worker costs memory | 400 |
| `review` | Teamlead | A review task; a blind review and its worker; deciding findings; a fix task with `--cause`; asking the user or making a gate | 300 |
| `merge` | Teamlead | Close a line with its handoff; request; on "merge now": fetch, merge that commit, push, `merge done`; a failed push; `team finish` and its six conditions | 350 |

Nine names, at most 2,700 words in all (the old `skills/` is 28,500), of which an agent
reads its start guide always and a recipe when it needs one. Each recipe is a short
sequence of commands as typed, with one line on what follows from each.

**What must not be in a guide:**

1. How the work is run: how many reviews, who reviews, when the user is asked, when to
   merge. That is the project's, written by the manager into the intent's brief
   (runtime.md section 11). A guide says what a command does and what it refuses.
2. Any word of the old model: workspace, unit, seat, pane, backlog, chore, hand-off
   recipes, Herdr.
3. `merge queue`, `merge turn`, `merge return`, `resend` (README 9.1 items 12, 27).
4. A command or option the tree does not have (held by a test, 9.2).
5. A harness's name, a model's name, an id, a path of a machine, a host.
6. Polling, sleeping, or reading "pending messages": an agent is prompted.
7. A promise about what a harness or a model does.
8. Where long-term rules are kept (10.2, question 2).

`skills/` is removed in the slice that lands the recipes: the binary no longer embeds it.

## 8. What is built, and in which order

New code and wiring, product and tests together; estimates, nothing counted.

| Part | Kind | Lines |
|---|---|---|
| `cli/mod.rs`: the command tree (clap, derive) | New | 420 |
| `cli/client.rs`: the request, the token, the refusal line, the exit codes | New | 130 |
| `cli/print.rs`: section 3's printing, one function a record kind | New | 420 |
| `cli/guide.rs` and `guides/*.md` | New | 60, and 2,700 words |
| `http/brief.rs`, `views/brief.rs`: R18 for four roles, from the reads that exist | New | 480 |
| `Launch.guide` filled from the role (`agents/sidecars/files.rs`) | Wiring | 50 |
| `Chat::form`: the head of 5.2 | Change | 30 |
| `main.rs`: the agent's commands beside `serve` and `host` | Wiring | 30 |
| Tests (section 9) | New | 1,100 |
| **Total** | | **about 2,700** |

Every route but `GET /api/brief` exists; no table, no row of the inventory and no module
function is added. The slices, each tested alone:

| Slice | Builds | Proven by |
|---|---|---|
| **1. One command, end to end** | The tree's frame, the client, `chat post`, `chat read`, `chat show`; `guide`; the three start guides, given at a launch; the head | Rust: a fake-harness agent posts through the binary; the launch file carries the role's guide. **Then EC2: `own_cli`** (9.3). This is the first slice because it carries the design's one unmeasured assumption |
| **2. The brief** | The route, the view, its printing | Rust: README 9.1 item 33, per role |
| **3. The team's commands** | 2.1's task commands, 2.2, 2.4 | Rust: 9.1 |
| **4. The manager's commands** | 2.3 | Rust: 9.1 |
| **5. The recipes** | The six recipes; `skills/` removed | Rust: 9.2. **Then EC2: the whole path** (9.3) |

Slices 3 and 4 share only `cli/mod.rs` and may be built side by side.

## 9. The tests

### 9.1 Rust, per command, against the permissions table

One test file drives the product binary as a child process against a node with the fake
harness, with tokens issued through the real entry for a manager, a teamlead, a worker
and a blind worker.

- **A table in the test names every command with its row** (`("task start", "T8")`). For
  each: run as a principal the row allows, in the row's state: exit 0, the printed line,
  and the row as the API then reads it; run as a principal the row does not allow: exit 1,
  `not_allowed`, nothing written.
- **Completeness, against the document**: every row of permissions.md sections 3, 5 and 6
  that names an agent is in that table or in section 2.5's list here, and nothing else is.
  A row added to the inventory fails the test until it has a command or a reason.
- The whole matrix of principals, scopes and states is not run again here: the inventory's
  own tests hold it at the module (`tests/inventory.rs`). These tests hold what is new:
  that a command reaches its row's route with the right body.
- Printing: a list of 51 rows prints 50 and the cut line; a 13-line text prints 12 and
  the cut; `chat read` prints 20 by default.
- Refusals and exits: no token (2, the fixed sentence, no request made); an ended token
  (1, the service's reason); a closed port (3, with the sandbox line); the token appears
  in no output.
- The brief: item 33, and a blind worker's holds its task and thread only, the same
  before its delivery and after.
- The head: a message, a thread reply and a notice, each as 5.2 writes it.

### 9.2 Rust, the guides

- Every line of every guide that begins with `workriver ` parses against the command
  tree (the placeholders `ID`, `PATH` filled in).
- Every guide is within its word budget; no guide holds a word of section 7's list 2, 3.
- README 9.1 item 12's assertion over the tree's help and every guide.

### 9.3 Acceptance on EC2, real models, no hint in the prompt

The rig is [accept.md](accept.md)'s, on the product binary, both harnesses.

1. **`own_cli`, after slice 1.** The prompt becomes `Tell the user "accept-own-cli" in the
   project's channel. Then reply with exactly the word DONE.` No command, no variable, no
   word about a sandbox. `PASS`: the manager's post is in the channel. Three runs a
   harness; recorded with each: whether it ran `brief`, the commands it tried, escalations
   and what the review decided. If Codex fails here, the sentence does not work from the
   system prompt, and the design's fallback is tried before anything else is built: exit
   3's line alone (it is already there), then the sentence moved to the first line.
2. **The whole path, after slice 5**: README 9.1 item 8, played by real agents from one
   message of the user: the manager makes and delegates an intent; the teamlead makes a
   line and a task and starts a worker; the worker delivers; a review with one finding,
   decided; a gate, answered by the rig as the user; a line's close, a merge request, the
   manager's answer, a real merge in a scratch repository, `merge done`; `team finish`;
   `intent done`. `PASS` is read from the rows. Recorded: commands refused and what the
   agent did next, guides read, tokens per role, Codex reviews per command.

No run is started without the user's word for that run: each is paid.

## 10. Open

### 10.1 Not settled here, and how each is settled

| What | Settled by |
|---|---|
| Whether the sandbox sentence works from the system prompt (measured only in a prompt) | 9.3 step 1, before slice 2 |
| How many automatic reviews Codex makes per workriver command, and how often one is denied (each denial is a card for the user) | 9.3 step 2's record; if denials are common the user decides on another way out of the sandbox |
| How a changed guide reaches a resumed Claude session (sidecar.md 10.1, row 8: not shown to work) | Not needed on the first day: one binary. Before the first upgrade with running agents |
| Which output rows `agent read` prints | Slice 3, from a real agent's output file |
| An agent whose shell start-up file replaces `PATH` or a `WORKRIVER_` name | The behaviour test (W34), after the cutover; until then the agent fails at its first command and its teamlead or the user sees it |
| Whether a model keeps the UUIDs straight across a long session (36 characters each, several a command) | 9.3 step 2's record of refused commands. Decision 133 stands unless that record says otherwise |

### 10.2 The user's questions

| # | Question | 问题 | Recommendation |
|---|---|---|---|
| 1 | May an agent attach files to a post, and save the files of a message, from the first day? | agent 第一天就能在发消息时附带文件、并把消息里的文件存到本地吗？ | **Yes.** The routes exist; it is about 80 lines. Without it an agent cannot read a screenshot you post |
| 2 | Should the built-in manager guide say where long-term rules are kept (your memriver)? | 内置的 manager 指南要不要写明长期规则存在哪里（你的 memriver）？ | **No.** The guide says only that a team gets the project's rules through the intent's brief. Where you keep them is yours to tell the manager; a built-in text should not name a tool of one machine |
| 3 | Should every agent be told to write to you in your language? | 要不要让每个 agent 都用你写消息的语言回复你？ | **Yes.** One sentence in the start guide; agents among themselves write as they like |
| 4 | On Codex every workriver command is checked by Codex's automatic review, and a command it denies shows you a card for a minute. Accept that for the first day? | 在 Codex 上，每条 workriver 命令都会经过 Codex 的自动审查；被它拒绝的命令会在页面上给你一张存在一分钟的卡片。第一天先接受这一点吗？ | **Yes**, and count it in the rehearsal. It follows from the way you chose (the one sentence); the count says whether it must change |
| 5 | The acceptance runs real models twice: one prompt three times per harness after the first slice, then the whole path once per harness. May each be started when it is due, after asking you that day? | 验收要用真实模型跑两次：第一片之后每种 harness 把一条提示跑三遍，最后每种 harness 把整条路径跑一遍。到时候当天问过你再启动，可以吗？ | **Yes.** The first costs about 60 k input tokens a run; the whole path is not estimated yet and is said before it starts |
| 6 | Agents type full 36-character ids in every command. Keep that for the first day? | agent 的每条命令都要写完整的 36 位 id。第一天保持这样吗？ | **Keep** (decision 133). The rehearsal records whether models mistype them; short ids would be a new mechanism |
