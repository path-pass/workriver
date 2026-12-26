# next: the task panel in the middle, the right column for conversation only, and the task's record as the present version has it

A design, second version, not yet approved by the user. When all of it is built its rules are in
[page.md](page.md), [chat.md](chat.md) and the files section 7 names, and this file is removed.
To look at: [page-mock/task-panel.html](page-mock/task-panel.html) (eight screens, light and dark).

Two things:

1. **The page.** A task's detail goes to a panel in the middle; the right column keeps
   conversation. In the right column only what is drawn changes: what is recorded, sent and
   delivered stays.
2. **The task's record gets back what the present version has**: a note and pictures on a gate's
   answer (2.4), a gate's options (2.5), files on deliveries, evidence and findings (2.6), whether
   a check passed (2.8), a finding's own fields and additions (2.9), a drop's who, when and why
   (2.10), and the kinds of task (section 8). These are tables, commands and rules, each with its
   own slice (section 9).

Marks: **USER** the user's own words cover it; **PROPOSED** this file's choice, for the user
to accept or change.

## 1. The user's words (2026-12-26)

1. «现行版本的中间栏的详细都应该保留 包括task的输入输出 gate的输入 review的输入»
2. «反过来右侧边栏塞了什么不应该塞得东西进去了？ 右侧边栏的意图是agent和agent，agent和人对话的地方，现在把task硬塞进去了？»
3. Templates come **after the cutover**, not never: «没有模版是因为现在有模板也会大量废弃节点，应该标注成main切换之后做吧»
   (an earlier «这个我确认过，现在的版本不需要» is about the version now). Findings decided by the teamlead: «这个是对的».
   Asking the agent that did the task: «这个被右侧的对话的metion取代了».

An earlier answer this moves: the delivery note is shown whole by default (2026-12-13, «a»),
asked about the thread. The note stays whole and unfolded; its place becomes the panel.

4. Of this design's first version: «关卡没有输入栏了». The gate's input field is back (2.4).
5. The kinds of task: «任务的种类放进一个 YAML 文件 现在不做。基本上 任务种类和现行版保持一致». It ends an
   earlier wish for a file of kinds, and with it all this file said of one.
6. Of the picture of a review's findings: «UI的列表的箭头»; «这个不能和原来的显示一样? 已接收是是谁接手».
7. Of what the present version has and the new model has not: the gate's note, «输入栏指的是user的备注»;
   «关卡答"有问题"时，一条一条写发现（级别、影响、位置） 现在不需要»; «关卡的回答里贴截图 需要»;
   «关卡给几个选项让你点 需要»; «在页面上直接"运行"关卡里的命令 有复制按钮就可以»;
   «交付、证据、发现上附文件 需要 这个都应该显示在中央栏»; «证据标出通过 / 失败 需要»;
   «任务是谁、什么时候、为什么放弃的；你自己放弃一个任务 需要填放弃理由»;
   «发现的影响、位置、建议各自一栏；事后给发现加补充 为啥没有».

**The rule for the whole panel, from 1 and 6**: where the present panel shows a thing and the new
model holds the fact, it is drawn as the present panel draws it: the same order, words and
marks. It differs only where the fact is not there, or where 2.7 says why; 2.7 names every
difference.

**What these words settle**: that the detail of a task, a gate and a review is kept in the
middle column (1), and that the right column is for conversation (2). **What they do not
settle**, and this file proposes: the exact layout, and each single removal from the right
column.

## 2. The panel

### 2.1 Where, and how it opens

- **USER**: in the middle column, with its Input and Output. As the present version has it:
  under the flow, the two side by side.
- **PROPOSED**, all below:
- With a task picked the flow view splits: the graph above, the panel below. The bar between
  them is dragged (and moved with the arrow keys), and its place is remembered per browser.
  The panel starts at 55 % of what is under the line key; the graph keeps at least 120 px and
  the panel 200 px. Each scrolls by itself, the panel's head staying. With nothing picked the
  graph has all the height. (The present page scrolls as a whole; the new middle does not.)
- After the split the picked node is brought into view if it is not (`Center`, which must also
  run when the graph's height changes, not only when the node does).
- **A click on a node, or on a task's chip, opens the panel in the middle and the task's
  thread on the right**, which replaces the channel as decision 128 says («替换»). The address
  is today's `?task=`.
- **An address with a task shows the flow**, also when the remembered view is code or agents
  (`intentView`: `view ?? (task ? 'flow' : kept)`). Page.md 3.3 says so already; today the
  kept view wins, and the panel would not be seen. The remembered view does not change.
- **Leaving the thread keeps the panel**: "← i14 channel" and the conversation / needs-you
  tabs change the right column only. The address gains `right=channel` (the task stays
  picked, the channel is on the right). Closing the panel (✕) unpicks the task and brings the
  channel back.
- **Esc does one thing a press**, outside a field and with no dialog open: the thread, then
  the panel, then the picked line. Today the thread's and the line key's listeners both act on
  one press; they become one handler.
- Picking code or agents unpicks the task, as today.
- Width: Input and Output are side by side while the panel is 560 px or wider (a container
  query), else Output goes under Input. Below 960 px (one column at a time) a node's click
  stays in "work" and the panel takes the graph's place, with "← flow"; the thread waits in
  "conversation". Today that click switches to "conversation".

### 2.2 The head

As the present one: the mark (the agent's for its work; the eye for a review; the gate's own
icon), then kind · agent · state, in the present words ("Implement · worker-b · Done", "Manual
test · Waiting for you"; the kind's words: section 8), and "blind" with its mark. At its right the link's icon, and
✕, which the present panel does not need. Its ground is violet only while a gate waits
(page.md section 2: violet marks where the user acts).

The second line starts as the present one: harness · model, what the agent reported it ran,
or what it was started with when it reported none; both when they differ. After it, new: the
task's number and title, the line's **branch** (from the intent read; today's thread head
prints the line's id), the tasks it comes after, as chips.

**A request that waits.** One line under them, "worker-b asks you something", which opens **that
request's card**. It is drawn from the requests waiting in "needs you" (the read that number
already uses), for a row whose `task` is this one: the task its agent is doing. It is never
drawn from the agent's state: an agent is `blocked` as a whole, and its request may be of
another task, or in a channel. So a delivered task whose worker is blocked on the next one
says nothing; a request with no task (a manager's, an idle agent's) is in "needs you" and in
its channel only; a blind reviewer's is its review's.

### 2.3 Input and Output by kind

| Kind | Input | Output |
|---|---|---|
| Implement, research | `text`, cut at the present height with "Show more". Each `note` as now: mark, "lead-14 added to what it asks · time", text; under the text, never merged into it, oldest first | The delivery note, **whole**: when `delivery_long`, its message is read (`GET /api/messages/{delivery}`); then **its files** (2.6) |
| Review | "Changes of `i14#9` …" and the commit (`reviewed_sha`, once delivered); a review may have no reviewed task, then no such line. Its own `text`, its notes | The findings (below), then the delivery note. Columns 1 : 2, as now |
| Gate | `text` (commands in code blocks with the copy icon), its notes, "the task before it was dropped" | While it waits: the answer's form (2.4). Every answer written: result, note, pictures, when, and a refused one's receipt in today's words |
| **All of them** | Under the rest, "Findings" as now: **the finding that caused it** (T5 takes a cause for any kind): the eye, the review's kind, `P2-3`, its text; and what was added to it; a click opens that review with the finding unfolded | Under the rest, without a heading, as now: **the evidence** (T10 takes it for any task not dropped, a gate too): ✓ or ✗ (2.8), command, copy icon, result, **its files** |

**A finding's row**, the present `FindingRow`: under its level and count, a chevron, `P2-1`, the
first line, and at the right what became of it. The chevron is lucide's (`ChevronRight` folded,
`ChevronDown` unfolded), 14 px in a column of its own, so that **no text moves when the row
unfolds**: the first line stays where it is and only then may wrap. Unfolded, in
this order: "Suggests accept: " and why; "If left: " the impact; "Where: " the places; its files;
the additions, each with who and when; "Note: " and the decision's note. What it does not have is
left out.

| State | At the right | The first line |
|---|---|---|
| `open` | "+1", its additions; "Suggests accept ·"; the teamlead's mark, "The teamlead decides" | |
| `accepted` | The agent icon, "Accepted by the teamlead"; with tasks it led to: "· Leads to" and each task's chip with its state ("To do", "Running", "Done", "No longer needed") | |
| `rejected` | The agent icon, "Rejected by the teamlead" | Quiet, struck through |
| `deferred` | The agent icon, the clock, "Deferred by the teamlead" | Quiet |

**Who**: only the intent's teamlead may decide a finding (T11), so the words need no column. They
name the role, never an agent: the seat may have changed hands since, and who sat there then is
not stored. The open row's mark is that of the teamlead now, from the intent's role row.
**Leads to** is every task whose `cause` is the finding, not `fix_task` alone, which is only the
first (README 5.6).

The number is the present one, `P3-1`: its place within its level, in the order of `no`. A review's
findings are all written with its delivery, so it never changes. The service works it out, once
(`Finding.name`), and the conversation uses the same.

A **`tests`** task may have findings too (section 8) and draws them so, after its note.

**Empty**: not started; not delivered yet; no findings yet; no findings; the present
"No tests were run" on delivered `implement` work without evidence. A gate not waiting yet says so
and has no form; its evidence is there already. A dropped task says "No longer needed" in its head,
then who, when and why (2.10), and shows what it has.

**Ids in the texts are chips** (page.md 3.4) here as in the conversation: the read brings the
names of the ids in every text the panel draws (section 4).

**Read**: the panel's own `GET /api/tasks/{id}`, live on `work` and `inputs`; a refusal is
"not here", a failure the usual retry. The flow's placeholder rule holds: the panel's place is
there at once, its text when read.

**Nothing pressed moves by itself** (page.md 10). The gate's form is the first thing in Output;
what may arrive (an answer, evidence) goes below it, and an addition grows Input only. Where
Output is under Input, an addition that arrives while the panel is open waits behind "1 new
addition" in a place kept for it.

### 2.4 The gate's answer: a note and pictures

**USER**: the input field is back, and pictures in it. **PROPOSED**: how.

**On the page**, the present form, its words and order: "Done" (picked at first) and "Problem", the
note ("Note (paste screenshots here)"), the button for pictures with its hint, the pictures each with
✕, "Submit". "Done" may have a note, "Problem" needs one; pictures alone do not say what failed. Files are
pasted, dropped or picked, with the limits and rows of the conversation's input box. It is
**the same form in the panel and on the gate's row in "needs you"**.

**One answer in progress per task**, whichever place it is written in: the result, the note,
the files, *and* "being sent", the refusal, and "sent, not read again yet" are kept by task id
outside both components, with one runner per task (`api/act.ts`'s `OneAtATime`; today each
place has its own). A press in one turns the form off in both; one answer is sent. It lasts
until the page is closed or the gate is answered; a refused answer leaves it as written.

**In the service**, the smallest way: a gate's answer already writes a message in the gate's
thread to the teamlead ("The user answered the gate: problem.", then the text). **The files are
that message's files.**

| Part | Change |
|---|---|
| The results | `done` and `problem`, the present words, for `pass` and `fail`, in the store, the API and the message; `answered` comes with 2.5 |
| `Verdict::Done` | Takes a note that may be absent; the store's check "pass has no text" goes. The message has the note under either |
| `gate_answer` | One column, `message_id?`: the message of an accepted answer; none for a refused one |
| `POST /api/tasks/{id}/answer` | `done` takes `text?`. JSON as now, or `multipart/form-data` with a part `answer` and the files, read by the post's own reader, with the post's limits (20 files, 32 MiB in 60 s). The files are pictures or any other |
| Rules | W26 as it is, with `attachment.add` on the gate's thread as in W32. The files are stored before the unit; the answer, the message and the files' rows are one unit. A refused answer has no message, so no files: the page still has them, and the bytes go at the next start as a lost post's do |
| Reading | `GateAnswer.files`, by `message_id`. The bytes by R16, unchanged: whoever may read the message, so the teamlead too |

| Turned down | What it costs |
|---|---|
| A second message, the user's own, with the note and the files | Two messages and two deliveries to the teamlead for one act, and the same column to tie them |
| Files on the answer itself, by 2.6 | Only the user reads a gate's answers (R24), and the teamlead has to see the pictures; and the machine fetches a **message's** files for its agent (machines.md section 6), never a row's |

**A limit to tell the user**: an agent cannot open any message's file yet. It sees each file's
name, type and size (`workriver chat show`); the paths of the files come with the files' step of
the multi-machine work (machines.md section 6). Until then a picture is for the record and for
people, and what the teamlead must act on has to be in the words.

### 2.5 A gate that offers options

**USER**: wanted. It keeps the present version's meaning (`GateResult::Answered`): **a pick
answers a question; it is not a go-ahead**. Nothing starts from it, or from any answer: the
teamlead reads it and decides.

| Part | Change |
|---|---|
| Who sets them | The teamlead: `task add --kind gate --gate decide … --option ID=LABEL… [--require-note ID]…`, as today's commands; `task edit` with the same, replacing the whole list, `--no-options` empties it. T5 as it is. Refused on any other gate or task, as now, and **once the gate waits**: the user must not press words that changed under the pointer. Then the teamlead drops the gate and makes another |
| An option | `ID`: 1 to 32 of `a-z`, `0-9`, `-`, once in the list, never `other`; `LABEL`: one line, 1 to 200 characters. 2 to 8 options. **"Other" is always there**, last, added by workriver, and needs a note |
| What follows | As now, `task add --after` a gate with options is refused until it is answered: what comes next depends on the pick |
| Stored | `task.options?`: a JSON list of `{id, label, needs_note}`, in the order given. Not the present A2UI form: nothing in the new model draws it, and this is all it says |
| The answer | `Verdict::Answered { option, note? }`; result `answered`, the present word; `gate_answer` has a column `option?` |
| `POST /api/tasks/{id}/answer` | `{"answered": {"option", "text?"}}`, with files as 2.4. Refused, with nothing written, as a failure without a text is: an option not offered; `other` or an option that asks for a note without one; `answered` at a gate with no options; `done` at a gate with options. `problem` is open to every gate |
| What the teamlead is told | The same message: "The user answered the gate: option `shared`.", then the note, then the files. The id and not the label: a system message holds no text an agent wrote (permissions.md 1.1), and an id cannot say anything. `task show` prints the options with their labels, and marks the one picked |
| Reading | `options` with the task (R7) and in `GateNeed`; `GateAnswer.option` |

**On the page**, the present form: "Answer" and "Problem"; under "Answer" the options as radio
buttons, none picked, with "say why" or "say what to do instead" beside those that need a note;
the note; pictures; "Answer", off until one is picked. The head reads "Question" with the scales,
as now. Answered: "Chose: LABEL", when, the note, the files. The same
in "needs you"; the pick is part of the one answer in progress.

### 2.6 Files on a delivery, on evidence, on a finding

**USER**: wanted on all three, and shown in the panel with the thing they belong to, not as
messages in the right column.

**One rule: a file belongs to one record, and whoever may read the record may read the file.**
A record is a message, a piece of evidence, a finding or an addition (to a task or to a finding).
`attachment.message_id` becomes `owner` (`message`, `evidence`, `finding`, `note`) and `owner_id`,
both always there; the indexes follow. The hash alone gives nothing, as now; the same bytes on two records are two rows and one file.

| Record | Its files belong to | Read by |
|---|---|---|
| A delivery | **The message of its note**, which it has already. So the machine fetches them for the teamlead with it, and no new owner is needed | R14, as any message's |
| Evidence | The row | R7; a blind worker what it wrote itself (R8) |
| A finding | The row, not its message in the thread, which the page no longer draws | R7; a blind worker its own (R8); the finding that caused a blind task: the id only, so not its files |
| An addition | The row, as the present version's additions have pictures | As the task or the finding it is on |
| A gate's answer | Its message (2.4) | R14 |

R16 reads: the row, then its owner through that owner's own read, which answers or refuses. No
other right is made, and no route: `GET /api/attachments/{id}` as it is.

| Command | |
|---|---|
| `task deliver TASK TEXT … [--attach PATH]…` | The delivery's. A finding's are named in its own entry (2.9) |
| `task evidence TASK … [--attach PATH]…` | |
| `task note TASK TEXT [--attach PATH]…`, `finding note` (2.9) | |

- **Writing.** T9 and T10, with `attachment.add` on the record written (T20 gains the owners);
  a blind reviewer too, on its own. The bytes first, then the record and its rows in one unit, as
  a post. Nothing is added to a record later and nothing removed.
- **The request** is JSON as now, or `multipart/form-data`: the JSON in a part named for the
  route, and the files, which the JSON names by their place (`"files": [0, 1]` on the note, on each
  finding). Each file is named exactly once, or the request is refused.
- **Limits**: those of a post (20 files, 255 bytes a name, 32 MiB in 60 s), for the **whole
  command**, its findings together. The budget is one path today (`POST_ROUTE`, asked in the
  guard, in the machine's local listener and on both ends of the link): it becomes "a route that
  carries files", one function over them. A command kept while the machine is cut off keeps
  its files, as a post does.
- **Reading**: `files` on `Evidence`, `Finding` and `Note`, and `delivery_files` on the task, one read for
  all of the task's records. `task show` prints name, type and size under each.
- **In the panel** as the present one: under the note; at the end of the evidence's line; in the
  unfolded finding. Pictures as thumbnails, others as chips with their name; a click opens the
  viewer or downloads (`next/attachments/Files.tsx`). A folded finding with files has nothing
  that says so, as now. The delivery's one line on the right does not list them.

| Turned down | Why |
|---|---|
| A message for each, owning its files | Evidence would have to write a message nobody asked for, and the page would have to hide it |
| A table of files for each record | Three tables, three reads and three removals at the start, of one thing |
| A column for each owner, two of them empty | A check that exactly one is there, and three indexes, for what one word says |

**The limit of 2.4 is felt more here**: an agent told to fix a finding cannot open its picture, and
the machine's fetching (machines.md section 6) is for messages only. That step has to take in
these owners as well: `workriver file ID`, which has the machine fetch one file the agent may
read into the agent's own directory and prints the path. **PROPOSED for that step**; until then the
words must say it, and the guides do ("an agent cannot open a file; say in words what it shows").

### 2.7 Where it differs from the present panel, and why

| Present | Here | Why |
|---|---|---|
| A violet head on every panel | Only on a waiting gate | page.md section 2 |
| The head has no title | Number, title, branch, predecessors on the second line; ✕ | Added: the graph above can be scrolled away |
| "The manager decides", the crown | "The teamlead decides", the teamlead's mark | The teamlead decides here; the crown is the manager's |
| "Accepted" is not shown beside the chip | "Accepted by the teamlead · Leads to", the task's state in words | Asked for by the user (6); the present chip says the state by colour only |
| "You can decide differently", and the buttons | Nothing | The user: the teamlead decides, «这个是对的» |
| The paths under "Changes of …" | The commit | Not read with a task; the code view has them |
| "Problem" opens itemised findings | The note | The user: not now (7) |
| "Run" beside a command | Copy only | The user: copy is enough (7) |
| A delivery's long note is cut, with "Show more" | Whole | The user's answer of 2026-12-13 (section 1) |
| The gate's commands after the additions | Before them | They are part of its text |
| An answered gate shows its note only | The result and the time first | Added: stored here |
| The commits, with files and lines | Nothing | A commit is not linked to a task |
| "Revise", a decision beside "Accept" | "Accept" with a note | The new model has three decisions; a note says how |
| "Ask the manager" | Nothing | The thread is beside it |
| A question asked and answered in the agent's terminal | Nothing | The request's card is in the conversation |

The mock draws all icons as the built page will. "← channel" and "→ teamlead" stay characters:
the built page has them in its texts.

### 2.8 Evidence that passed or failed

**USER**: wanted. `evidence.outcome?`: `passed` or `failed`. `task evidence TASK --command C
--result R` needs one of `--passed` / `--failed`; `result` stays the words beside it ("41 passed"),
the present `summary`. It is the agent's word, as the rest of the row; nothing is concluded from
it: a failed check does not hold a delivery, as now. The page draws ✓ or ✗, with the words
"passed" / "failed" for a screen reader; `task show` prints the word. Absent for a row written
before, or by a command line of an earlier build: then no mark, never ✓.

### 2.9 A finding's fields, and what is added to it later

**USER**: asked why they are not there. The first draft's data table made a finding a level and a
text, and that was never put to the user. They come back as the present `NewFinding` has them.

| Field | Rule |
|---|---|
| `text` | The problem; needed |
| `impact` | What happens if it is left; needed |
| `places` | One or more file paths, with a line if there is one; needed. Text, never opened by the service |
| `suggestion?` | `accept`, `reject` or `defer`, and one sentence why. The reviewer's; the teamlead decides all the same |

**Writing them**: `task deliver TASK TEXT --reviewed SHA --findings FILE` (`-`: standard input), the
present option and its JSON: a list of `{severity, problem, impact, where, suggestion?, attachments?}`,
the files as paths. It **replaces** `--finding` and `--finding-file`: one form cannot leave a field
out by mistake. An entry that lacks one is refused with its place in the list and the field, and
nothing is delivered. A command line of an earlier build sends findings without the fields and is
refused the same: a machine has to be updated with the service, said in the refusal.

**Additions**: `note.finding_id?`; `finding note FINDING TEXT [--attach PATH]…`. As now, by the agent
that reported it or the teamlead of its intent, at any time after the delivery, also when it is
decided; a blind reviewer to its own. The present version lets the user too; here the user writes
in the thread. Nobody is sent a message, as with `task note`: the teamlead tells whom it concerns.
Shown in the unfolded finding, counted in its row, and under a task it caused.

### 2.10 A dropped task: who, when, why

**USER**: wanted, and a drop needs its reason. `task.dropped_by?` (an agent's id, or the user),
`dropped_at?`, `dropped_reason?`, all or none. `task drop TASK TEXT`: without a text, refused.

As the present panel: between the head and the Input, "lead-14 marked it no longer needed, time",
then the reason. The user's own reads "You marked it no longer needed".

**The user drops a task: a change of who may act, for the user to confirm.** Today only the teamlead
may (T7). As the present version has it: at the foot of the panel of a task not done, "No longer
needed…", which opens a field for the reason and two buttons.

- A row of its own beside T7: `task.drop` · the task · user · the intent under way, the task not
  delivered, answered or dropped; the reason. `POST /api/tasks/{id}/drop`, the same route.
- **The teamlead is told** by a system message in the task's thread: "The user dropped this task.",
  then the reason, which is the user's text (as a gate's answer is). The present version tells the
  task's agent as well; here the teamlead does, since it holds the plan and the agent may be in
  another turn. An agent still working is not stopped by it.
- What waited on the task is as with the teamlead's drop: a gate waits and says so (X17).

## 3. The right column

### 3.1 A task's thread

Its head is **one line that names the task**: `i14#9 <title>`; a click on it shows the panel
if it was closed. Nothing else of the task is there. Then the messages and the box, as today;
the default recipient stays the teamlead, and the agent that did the task is picked or @'d.

A record in the conversation is **one line and a link**, as a merge request is today: who, what,
the task's name, "see the result". The line says what happened then, not the state now.

### 3.2 Every row

The 13 the ground document calls a record or an action, then the 7 it calls both. **USER**: the
detail is in the middle, and the right column is for conversation. **Every row below is
PROPOSED**: which thing counts as conversation, and whether a line of it stays.

| # | Thing | After this change | Mark |
|---|---|---|---|
| 1 | The thread's head: kind, state, line, agent, dependencies, models | The panel's head. The thread keeps the task's name in one line | PROPOSED |
| 2 | The evidence in the head | The panel, Output | PROPOSED |
| 3 | "A task was created" (the root) | In the channel: one line with a link (its replies hang under it). In the task's own thread: not drawn, since the head says it | PROPOSED |
| 4 | "Assigned to you" | Hidden with workriver's messages to agents, shown by the same switch. It is workriver's fixed text, though the teamlead's command signs it, so the switch's rule gains this one kind | PROPOSED |
| 5 | Each finding | The panel, Output. No line of its own: the review's delivery line has the counts | PROPOSED |
| 6 | A gate answered (to the teamlead) | The panel, Output. The message stays under the switch, one line when shown | PROPOSED |
| 7 | Merge request, merge result | As today: one line, a link to the merges | PROPOSED: no change |
| 8 | An agent stopped, closed, restarted, out of quota | As today: one line, a link to the agent; to an agent, under the switch | PROPOSED: no change |
| 9 | An idle reminder | As today: under the switch | PROPOSED: no change |
| 10 | An intent abandoned or superseded | As today: one line | PROPOSED: no change |
| 11 | A to-do started | As today: one line (decision 134) | PROPOSED: no change |
| 12 | An approval settled or expired; a question that cannot be shown | As today: on its card | PROPOSED: no change |
| 13 | "Needs you" | As today, the column's second choice (decision 128) | PROPOSED: no change |
| 14 | An approval request | **Stays a card in the conversation**: the agent asks a person and waits for the answer. The panel has the line of 2.2 | PROPOSED |
| 15 | A model's question | The same | PROPOSED |
| 16 | A denial, "approve one retry" | The same | PROPOSED |
| 17 | A gate | Text, additions, form, answers and evidence in the panel; the row in "needs you" has the same form (2.4). In the thread one line, "gate `i14#8` is waiting for you", with a link and no buttons | PROPOSED |
| 18 | A delivery and its note | The note in the panel. In the thread one line: who delivered, for a review the counts by level, a link | PROPOSED. It moves the place of the 2026-12-13 answer (section 1) |
| 19 | A line's and a team's handoff | As today, a card with its text: the teamlead tells the manager, it is of no one task, and its whole text has no other place | PROPOSED: no change |
| 20 | "What you sent did not get through" | As today, beside where it was sent (decision 127) | PROPOSED: no change |

An address or a link that names one of the messages no longer drawn (3, 4, 5) still draws it,
as one line, as the switch's rule does today. What counts as read is untouched: none of them
is a message to the user.

### 3.3 "Needs you"

- A gate's row opens the **panel** in the middle, and the right column **stays on "needs
  you"**, so several can be gone through. Today it opens the thread at the gate's card.
- A gate's row says "2 additions" when it has any: it can be answered without opening the gate. PROPOSED; needs the count of section 4.
- An approval's row opens its card in the thread, as today, and the panel with it (its address
  names the task). A message's row is unchanged.

## 4. What the API must add

But for what 2.4 to 2.10 and section 8 say, all of it is stored already: no schema change, no new
route, no new right. `{at}` is the row's
`created_at` as text, as `GateNeed.since` is.

| Where | Field | Source |
|---|---|---|
| `Note` | `at` | `note.created_at` |
| `Finding` | `leads_to`: the ids of the tasks it caused | One read for all of the review's findings by `task.cause`; their numbers and states are in the intent's flow, which the page has |
| `GateAnswer` | `at` | `gate_answer.created_at` |
| `GET /api/tasks/{id}` | `cause_finding`: the whole `Finding`, beside `cause` | `WorkStore::finding`, in the same view. Read by `show_finding` on its own review, so by that review's rights; left out where that answers "not here" (a blind reader). For every kind. Put in `views::TaskParts` as `answers` is, so that a conversation's cards do not each read one |
| `GET /api/tasks/{id}` | `names`, beside `task`: the names of the ids in its text, notes, short delivery, findings and their decisions, the cause, and a gate's answers | `views::names::of_texts`, one batch in the same view, as a conversation's page has it. An id of something the reader may not read is "not here"; a blind reader gets no names, only the ids (R8) |
| `GateAnswer`, `Evidence`, `Finding`, `Note`, the task | With the record's slices: `files`, `option`; `files`, `outcome`; `files`, `impact`, `places`, `suggestion`, `notes`; `files`; `delivery_files`, `options`, `reviewer`, `gate`, `dropped` | One read of files for the task (2.6); one of additions to its findings; the rest its own rows |
| `Finding` | `name` (`P3-1`) | Counted in the read |
| `GateNeed` | `notes`: how many | One count over `note_task` for all the gates of the read |

Added fields only: the CLI's structs pass over what they do not name. When a finding was
decided is **not** stored on its own (`updated_at` moves again when a fix task is first
linked), so the panel does not say it.

## 5. The present components

| Present | In `next/` |
|---|---|
| `work/TaskDetail.tsx` | **Written anew** as `intents/TaskPanel.tsx`, with its layout classes copied: two thirds of it is units, commits, sessions, terminals, templates and drafts the new model has not |
| `content/Prose.tsx` | **Carried**: its cut-and-measure part becomes an exported `Fold`, used by the old page with the old Markdown and by the panel with `next/app/MarkdownView` |
| `Added` (in TaskDetail) | **Written anew**, about 20 lines, the same look: the author is an id, never the user; its pictures come with 2.6. A finding's additions use it too |
| `Checks` (in TaskDetail) | **Written anew**, about 15 lines; `.check`'s CSS carried |
| `work/Findings.tsx` | **Written anew** on `ui/primitives/collapsible`; `.fgroup`, `.frow`, `.fchev` carried; the row and its words as they are (2.3). Decide has no source here. No scroll area of its own inside the panel's |
| `work/GateForm.tsx`, `GateSteps.tsx` | Not carried. Its form is the model for 2.4's, written anew in `next/intents/GateForm.tsx` for the panel and "needs you"; `Answer` moves there from `next/chat/cards/Gate.tsx`. The input box's file handling (`AttachedFiles`, paste, limits) is taken out of `Composer.tsx` for both |
| `conversations/Discussion.tsx` | Not carried: the thread is that place (section 1, 3) |
| The words | `finding.*`, `gate.done`, `gate.problem`, `gate.note`, `evidence.none`, `io.*` and the states go into the `next` dictionaries as they are in all three languages, "manager" become "teamlead". `task.states` takes the present words everywhere in `next/`, so that a state has one word on the page |
| `ui/Icon`, `ui/CopyButton`, `ui/Tip`, `agents/Mark`, `lib/storage` | As they are. `lib/useResize` sets a width; the height bar needs it to take an axis |

Gone from `next/` at the end: `chat/TaskHead.tsx`, the gate's and the finding's card, the
delivery card's note.

## 6. In the present panel and not in the new model

The user went through the list on 2026-12-26 (section 1, 7).

**Wanted, designed here**: the note with either result and its pictures (2.4), a gate's options
(2.5), files (2.6), evidence that passed or failed (2.8), a finding's fields and additions (2.9), who
dropped a task, when and why, and the user dropping one (2.10); the kinds of task (section 8).

**Not now, said by the user**: a gate's "Problem" as itemised findings; "Run" beside a command; the
kinds in a file. **After the cutover, said by the user**: templates, with done / left out.

**Not spoken to yet**, so not built, and on the page for the user: "Draft conclusion when you are
done"; a task's own commits; the paths a review is about; undoing an answer in the seconds after
it; an amended delivery marked as such (a delivery is not amended in the new model).

## 7. The spec, rewritten

### 7.1 page.md

**3.2, the rule.** Its first sentence stays: a thing's whole content is in one place. Added
after it: "**A task's record is in the middle, what is said about it is on the right.** The
right column is where agents talk with agents and with people (the user, 2026-12-26); a record
appears there as one line with a link. A request an agent waits on (an approval, a question, a
denial) is talk: its card is its one place." In the table:

| Thing | Its one place | References elsewhere |
|---|---|---|
| A task: its facts, its text and the notes added to it, its delivery note, evidence and findings; a gate's text, additions and answers | Its panel, under the flow (middle, section 5.1a) | Its node; its chip; its thread's head (its name); one line in a conversation for its making, its delivery, a gate's waiting; a gate's row in "needs you", with the same form |
| An approval, a model's question, a denial | Its card, where it was posted: the thread of the task its agent was doing, else the channel (right) | A row of "needs you"; one line on the panel of the task its agent is doing |

(The first replaces the row "A task: its facts" and, but for approvals, the row "A task's
delivery note, findings, gate, approvals".) The rows of a message, a line, the merges, an
agent, a machine stand.

**5.1.** "Nothing else: the rest of a task is in its thread's head" becomes "Nothing else: the
rest of a task is in its panel (5.1a)". "A click on a node picks it … and opens its thread in
the right column" becomes "… opens its panel under the graph and its thread in the right
column". Section 2 of this file becomes **5.1a**.

| Section | Change |
|---|---|
| 1, "A click on a task" and "Cards" | The panel and the thread; no gate, delivery or finding among the cards |
| 2, row `work/` | "the task's facts head its thread" becomes "the task's panel is under the flow, as the present page has it" |
| 3.3 | `?task=`: the flow, the node picked, its panel and its thread; `right=channel` added |
| 3.4, a task's row | "its thread open" becomes "its panel and its thread open" |
| 7.1, "A task's thread" | Section 3.1 of this file; the whole note by default moves to 5.1a; the root is not drawn in its own thread |
| 7.1, the switch; 8.1's first paragraph | "The record kind has no part in this choice" gets its one exception: `assigned` |
| 7.2, a gate's row | Opens the panel, the column stays; "N additions" |
| 8, first paragraph; 8.1's rows of a task made, a delivery, a finding | A gate is answered in its panel or its row; one line each, a finding none |
| 8.2 | Moves to 5.1a as the gate's Input and Output, with 2.4; its rules (150, every answer listed, a dropped predecessor) unchanged |
| 10, W26 | Where: "its panel; its row in needs you" |
| 13 | Esc's order; below 960 px a node opens its panel in "work" |
| 5.1, a node | The kind's name after the number |
| 14.2 | The answer to a gate takes files as a post does, within the same budget |
| 14.1, `tasks/{id}` and `needs` | Read by the panel; the fields of section 4 |
| 15, item 5 | "One read beside item 4's; a long note's message is a second" |

### 7.2 chat.md

Section 6's table and section 7's rule, "every notice is a message with an @", **stand as they
are**: they say what is written, for whom and how it is delivered. Three sentences change, all
about drawing: section 1's "A task's text, its worker's questions, its delivery, its findings
are replies there" loses its text and findings as seen on the page ("the messages of its
making, delivery and findings are in its thread; the page draws them as one line or not at
all, page.md 8.1"); section 7's "The page draws it as a card" becomes "The page draws it by
page.md 8"; section 9's last paragraph names `assigned` with the hidden ones. wire.md 4's
"a thread's head" becomes "the panel's chips".

### 7.3 The other files

| File | What changes |
|---|---|
| data.md | `task`: `kind` of six, `reviewer?`, `gate?`, `options?`, `dropped_by?`, `dropped_at?`, `dropped_reason?`; `result` `done` / `problem` / `answered`. `gate_answer`: `message_id?`, `option?`. `evidence.outcome?`, and "no column is kept for it now" goes. `finding`: `impact`, `places`, `suggestion?`, `suggestion_why?`. `note.finding_id?`. `attachment`: `owner`, `owner_id` |
| inputs.md 2.2 | The three results, the note, the option, the files |
| permissions.md | T5 (kinds; options only before the gate waits), T7 (a reason), a row for the user's drop, T9 and T10 (files, `outcome`), a row for `finding note`, T20 (owners), W26 (option), R16 ("whoever may read the record it belongs to") |
| agents-cli.md 2.2, 2.4 | `task add`, `task edit`, `task drop`, `task deliver`, `task evidence`, `task note`, `finding note` |
| machines.md section 6 | The other owners' files |
| README.md, code.md | The term "task"; the template library is "after the cutover", as the user put it, not "not in the new model" |
| `guides/` | `plan.md`: the kinds and when to use each, options and that a pick is no go-ahead. `review.md`: the reviewers. `task.md`: `--passed` / `--failed`, `--attach`, the findings' JSON, "an agent cannot open a file". `merge.md`: "wait for the user to pass the gate" becomes "to answer the gate done" |

## 8. The kinds of task

**USER**: basically the same as the present version, fixed in code. The four kinds of today came
from the first draft's data table and were never put to the user.

| | Values, as the present version's | `task add` |
|---|---|---|
| `kind` | `implement`, `review`, `tests`, `gate`, `design`, `research` | `--kind` |
| `reviewer`, of a review | `code-review` (when none is given), `security-review`, `architecture-review` | `--reviewer` |
| `gate`, of a gate | `deploy`, `test`, `decide`; needed | `--gate` |

**Stored** as `task.kind` and two columns, `reviewer?` and `gate?`, each only on its kind. Set at
`task add` and not edited. `kind = 'gate'` and `'review'` in the queries and the partial index stay
as they are. **On the wire** the same three strings, the two absent where they do not apply, in the
task and in `GateNeed`. `kind` stays a string: a command line of an earlier build prints `design` as
it prints `research`, and cannot make one. It sends `--kind gate` without a kind of gate and is
refused with the three.

**Shown** in the present words and icons, from the page's dictionaries in three languages: a review
by its reviewer ("Architecture review", the eye), a gate by its kind ("Manual deploy", "Manual
test", "Confirm design", each its icon; "Question" with options), the rest by their kind; in the
panel's head, on the node after its number, and in the row of "needs you".

### 8.1 The rules they carry in the present version

Read in `main` (`workriver-core/src/work/`, `conversations/questions.rs`,
`server/delivery/messages.rs`). **All the proposals are PROPOSED.**

| Present rule | Proposal |
|---|---|
| Only a review has a reviewer, `code-review` when not said; only a gate has a gate's kind, and it must be said | **Carried over** |
| Findings are delivered by a review or a `tests` task only | **Carried over**: `tests` may have findings and needs no commit. A line's open findings and a merge request's list count them |
| A cause is a finding of a review or of tests; never of implement, design, research | **Follows** from the row above |
| Options only on a `decide` gate; nothing is added after it until it is answered | **Carried over** (2.5) |
| A choice is refused on a gate that confirms a design | **Not carried**: it needs the walk below, and does no harm |
| A design's and a research's delivery needs a note | **Holds already**: every delivery does |
| "No tests were run" is said of delivered `implement` work without a check, not of a design or research | **Carried over** (2.3) |
| Which design a `decide` gate asks about, through the reviews between; which revision stands in a design's place | **Name only for now**: a gate's `--after` says what it follows, and the page shows it |
| After a `decide` gate the manager's message says "confirmed the design" and what to do next | **Name only for now**: the message says done or problem. The guide says that a design refused is revised as a new `design` task and asked again |
| A design or research is discussed with its agent until its gate is answered, and that agent is kept | **Name only for now**: an @ in the thread, as the user said. The guide says to keep the agent until then; nothing holds it |
| A later task is shown the notes of the designs and research before it | **Name only for now**: the teamlead puts what matters into the task's text |
| `--blind` also for `tests`, `design` and `research` | **Not carried**: blind stays a review's, since its worker is bound to a review (T6a) |
| A gate may stand before a task as its blocker (`--blocks`) | **Not carried**: `--after` does it here |
| Steps, rounds and a template's order | **After the cutover**, with the templates |

A merge request lists `implement` as its implementation, as today; `design` and `research` are not
listed; `tests` stands with the reviews.

**A review of a design** (`architecture-review`, as the present template has it) still has to name
the commit it read (T9). A design that is only a delivery note has none, so the guide says to commit
the design to its line's branch first. Dropping that need for such a review is not proposed: the
findings would be about a text nobody can open again.

## 9. Slices

Each can be merged and shown, and takes a thing out of the right column only when it is in the
middle. Lines are estimates, product / tests.

**The panel, on today's record**

| # | Slice | Product | Tests |
|---|---|---|---|
| P1 | **Implement and research**: the split, the address (`right=channel`, a task means flow), Esc, narrow width; head with the waiting request, Input, Output; **evidence and cause for every kind**; the API's `at` on notes, `cause_finding`, `names`. For these two kinds the thread's head becomes one line and the delivery one line. A review and a gate open the panel with head, Input and evidence, their thread as it is | 620 page, 160 Rust | 540 |
| P2 | **Review**: findings as 2.3 draws them, with the fields there are; a cause's link landing on its finding, `leads_to`, `name`; the finding cards and the review's delivery card go | 230, 40 | 260 |
| P3 | **Gate, with the note and the pictures** (2.4): the form, one answer in progress for the two places, the row's click and "N additions"; the results' words, the column, the route's body and budget, `at`; the gate card goes | 330, 190 | 480 |
| P4 | **What is left on the right**: `assigned` under the switch, the root not drawn in its thread; `TaskHead` and unused words deleted | 60 (and about 250 deleted) | 90 |

**The record brought back**: each with its table, command, rule, guide and row of the panel

| # | Slice | Product | Tests |
|---|---|---|---|
| F1 | **Kinds** (section 8) | 90 page, 260 Rust | 300 |
| F2 | **Evidence passed or failed** (2.8) | 15, 50 | 50 |
| F3 | **Files** (2.6): the owner, R16, the commands, the routes' budget | 40, 320 | 320 |
| F4 | **A finding's fields and additions** (2.9); after F3, since its JSON names files | 90, 300 | 320 |
| F5 | **Options** (2.5); after F1 and P3 | 90, 200 | 230 |
| F6 | **Drop** (2.10): the reason; the user's drop (about 60 and 80 of it, if the user confirms it) | 110, 130 | 180 |

| | Product | Tests |
|---|---|---|
| The panel | 1,630 | 1,370 |
| The record | 1,695 | 1,400 |
| **All** | **about 3,300** | **about 2,800** |

**Order.** P1 and P2 need none of the record's slices and ship first; P3 brings the field the user
missed. **F1, F2 and F4 are better early**: a task, a check or a finding written before them never
gets what it lacks. Proposed: P1, P2, P3, P4, then F2, F1, F3, F4, F5, F6. F1, F5 and F6 change the
`task` table and do not run side by side, nor F3 and F4. The user can look after P1. Until its
F slice a row is drawn without what is not stored: no ✓ or ✗, a finding's text whole, "Implement",
"Review" and "Gate" as the only names.

**What is written before** is kept: each slice adds a migration. New columns are empty on old rows and
the page leaves out what is empty; `pass` / `fail` become `done` / `problem`; an old gate has no kind and
is called "Gate"; `attachment` gets `owner = 'message'`. "Needed" is a rule of the command, not
of the column.

The first version said 1,400 and 1,110. That left out the shared reads (names, cause), older
command lines and two places for one gate, and held nothing of the record. Still estimates, counted
from the files each touches: a third more would not surprise. **Each slice puts its part into the
spec; this file is removed by whichever lands last**, so what is not built yet is still written here.

**The additions to a gate are shown from P1 on**: a teamlead's addition to a gate is drawn
nowhere today, so it should not wait.

**Tests.**

- Unit (vitest), the panel: each kind in each state, with and without notes, evidence, findings;
  **a gate with evidence, notes and an accepted cause; a review with no reviewed task**; a long
  note read whole, and its failed read; a text cut and opened. The waiting line: a delivered
  task whose worker is blocked on another says nothing; a request in a channel; a blind
  reviewer's.
- Unit, a finding's row: each state's words, marks and strike; two tasks led to, one dropped; the
  chevron's box and the text's left edge the same folded and unfolded (page test); a review whose
  teamlead has changed since says the role.
- Unit, the gate's form: "Done" with and without a note, "Problem" without one refused, files
  pasted, removed, too many; the draft seen in both places; **the first answer held back, a
  press in the other place: one POST**; a refused answer keeps note and files.
- Unit, the right column: the one-line records, the switch and `assigned`, the address's new
  forms, both ways.
- Rust: the new fields; `cause_finding` and `names` absent for a blind reader; **an id of another
  intent named, one the reader may not read "not here"**; `done` with a note; an answer's files
  readable by the teamlead, in one unit with the answer, none for a refused one; the budget.
- Rust, options: 1 and 9 refused, a doubled id, `other`; set on a `test` gate or
  a review refused; a task after an unanswered one refused; changed before the gate waits, refused
  after; each refusal of the answer writes nothing; `other` with a note; the message holds the id and never the label; nothing is started by a pick.
- Rust, files on records: a delivery, evidence, a finding and an addition each with two, in
  order; a file named twice or by nothing refused; a refused delivery leaves no row; 21 files over three
  findings refused; R16 for each owner, **a blind worker its own, not another's nor its cause's**,
  an agent of another intent; the start's removal keeps what any owner names; the budget on each
  route and through the link; a command kept through a cut arrives with its files.
- Unit, files in the panel: each in its place, none in the right column.
- Rust, kinds: each of the six made and read back; a reviewer on a gate, a gate's kind on a review, a
  gate with none refused; `code-review` when not said; findings of `tests` accepted, counted on the
  line, a cause; of `design` refused; a merge request's lists; an earlier command line's readers of
  `task list`, `task show` and the brief over the new answers; a review of a design without a commit
  refused; the three languages have a word for each.
- Rust, the rest of the record: evidence with neither outcome from an earlier command line; a
  finding without an impact, a place, or with an unknown suggestion refused, by its place in the list,
  and nothing delivered; `P2-1`, `P3-1` counted by level; an addition by its reviewer, by the
  teamlead, refused to another worker; a drop without a reason refused; **the user's drop**: of a task
  to do, doing, a waiting gate; refused of a delivered one; its message to the teamlead once.
- Rust, the migrations: a store of today with each kind of row opens, and reads as said above.
- Unit: no mark for evidence without an outcome; a dropped task's line for an agent and for the user.
- Page tests (Chromium and WebKit): a click on a node opens the panel and the thread, the node in
  view; a note added to a gate is seen in the open panel, and the form has not moved (a row in
  `still.spec.ts`); a gate answered in the panel with a pasted picture leaves "needs you" and
  shows the picture; "← channel" keeps the panel, ✕ closes it, Esc in order; a chip pressed from
  the code view lands on the flow.
- To change: `conversation.spec.ts`, `needs.spec.ts`, `still.spec.ts`,
  `perf/conversation.perf.ts`, which look for the thread's head and the cards. Perf: item 5
  (200 / 500 ms) measured with the long thread opening beside it.

## 10. Limits

- **A gate passed without having seen an addition stays possible**: one written between the
  read and the press. The answer does not say what the user had seen, and this design adds no
  such check.
- An agent cannot open any file yet (2.4, 2.6).
- Files are never removed (data.md 1), and records that carry them will be many: a delivery with
  screenshots is some MiB for good. No limit in all is proposed; the count is to be looked at.
- The line of a waiting request follows the task its agent is doing **now**. A request raised in
  a channel by an agent that then starts a task is shown on that task; the link still goes to the
  card where it is.
- The mock is a picture: heights, the 55 %, the 560 px are chosen by looking, not measured. The
  graph's re-centring on a split was read in the code, not tried.
- The present version's pictures were taken of its sample mode with this design's sample text,
  not of the user's data. They have no template list and no "Questions" box, because the sample
  tasks used carry none.
- The user's screenshots were known here from their description only.
- How often a task has notes, or a review text beyond its title, in real data: not read.
- The rules of section 8.1 were read in the code, not tried.
